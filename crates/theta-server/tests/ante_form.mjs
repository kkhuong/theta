// Run by tests/ante_form.rs: the ante, the raised level and the payout model drawn in every state of the ante, on both
// postflop pages (payoutform.js, amountswitch.js), and the ante's fields used as a hand uses them. A node has no page: a
// small one stands in. Exits 1 and prints the failures.
//
//   node tests/ante_form.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

class Node {
  constructor(tag) { Object.assign(this, { tag, dataset: {}, style: { setProperty() {} }, attrs: {}, kids: [], on: {}, className: '' }); }
  classList = { add() {}, remove() {}, toggle() {} };
  append(...xs) { this.kids.push(...xs); }
  replaceChildren(...xs) { this.kids = xs; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  addEventListener(k, f) { (this.on[k] ??= []).push(f); }
  querySelectorAll() { return []; }
  set textContent(v) { this.kids = [String(v)]; }
  get textContent() { return this.kids.map((k) => (k instanceof Node ? k.textContent : k)).join(''); }
  all() { return [this, ...this.kids.flatMap((k) => (k instanceof Node ? k.all() : []))]; }
}
globalThis.Node = Node;
globalThis.window ??= { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) };
globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.document = { createElement: (t) => new Node(t), createElementNS: (_, t) => new Node(t), addEventListener() {}, querySelectorAll: () => [], body: new Node('body'), documentElement: new Node('html') };

const [jsDir] = process.argv.slice(2);
const mod = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const [{ payoutSection }, { amountSwitch }, A, P, M] = await Promise.all(['payoutform.js', 'amountswitch.js', 'amounts.js', 'postflopform.js', 'multiwaymodel.js'].map(mod));
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };

const PAGES = { '2-way': P.freshForm, '3-way': M.freshForm };
const page = (f) => {
  const root = new Node('form');
  const draw = () => root.replaceChildren(...[amountSwitch({ f, save() {}, redraw: draw }), ...payoutSection({ f, save() {}, redraw: draw })].flat(9).filter((x) => x instanceof Node));
  draw();
  const by = (label) => root.all().find((e) => e.attrs['aria-label'] === label);
  const put = (label, v) => { const el = by(label); el.value = v; for (const k of ['input', 'change']) for (const g of el.on[k] || []) g({ target: el }); };
  return { by, put, text: () => root.textContent };
};

let drawn = 0;
for (const [name, fresh] of Object.entries(PAGES)) {
  for (const model of ['chip', 'icm', 'satellite', 'fgs', 'continuation']) {
    for (const anteType of ['', 'none', 'regular', 'bb_blind_first', 'bb_ante_first']) {
      for (const ante of ['', 0, 1]) for (const nextAnte of ['', 0, 2]) for (const nextAnteType of ['', 'regular', 'bb_blind_first']) for (const amounts of ['bb', 'chips']) {
        const at = `${name}, ${model}, ante ${anteType || 'not chosen'} ${ante}, raised ${nextAnteType} ${nextAnte}, ${amounts}`;
        try {
          const p = page({ ...fresh(), model, anteType, ante, nextAnte, nextAnteType, amounts, bigBlind: 4, sb: 2 });
          eq(`${at}: who pays the raised one is asked`, !!p.by('Raised ante from'), model === 'fgs' && anteType === 'none');
          eq(`${at}: no size`, p.text().includes('no size: not said'), !!anteType && anteType !== 'none' && !(ante > 0) && model !== 'fgs' && model !== 'continuation');
          drawn++;
        } catch (e) { bad.push(`${at}: ${e.stack.split('\n').slice(0, 2).join(' ')}`); }
      }
    }
  }
  // As a hand does it: none now, the raised one from the big blind; then per player, so its size is asked again.
  const f = { ...fresh(), model: 'fgs' };
  const p = page(f);
  p.put('Ante', 'none'); p.put('Raised ante from', 'bb_blind_first'); p.put('Raised ante', '2');
  eq(`${name}: none now, the big blind pays the raised one`, [f.anteType, f.nextAnteType, Number(f.nextAnte)], ['none', 'bb_blind_first', 2]);
  p.put('Raised ante from', 'bb_ante_first');
  eq(`${name}: the other order keeps its size`, Number(f.nextAnte), 2);
  p.put('Raised ante from', 'regular');
  eq(`${name}: per player it is asked again`, f.nextAnte, '');
  p.put('Raised ante', '0.25');
  A.takeGame(f, { sb: 1, bb: 2 }, 'chipUnit');
  eq(`${name}: a cash game's blinds leave no raised ante`, [f.anteType, f.nextAnteType, f.nextAnte], ['none', '', '']);
  Object.assign(f, { nextAnteType: 'regular', nextAnte: 1 });
  A.takeGame(f, null, 'chipUnit');
  eq(`${name}: without the game neither`, [f.anteType, f.nextAnteType, f.nextAnte], ['', '', '']);
  // A payer without a size: said beside the field, and gone when the size is typed.
  const g = { ...fresh(), model: 'chip' };
  const q = page(g);
  q.put('Ante', 'regular');
  eq(`${name}: no size`, [q.text().includes('no size: not said'), A.sayBlinds(g, {}).ante], [true, undefined]);
  q.put('Ante per player', '0.25');
  eq(`${name}: a size`, [q.text().includes('no size: not said'), A.sayBlinds(g, {}).ante], [false, 0.25]);
}
eq('forms drawn', drawn, 2 * 5 * 5 * 3 * 3 * 3 * 2);
if (bad.length) { console.error(`${bad.length} failures\n${bad.slice(0, 20).join('\n')}`); process.exit(1); }
console.log('ok');
