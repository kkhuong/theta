// Run by tests/ante_form.rs: the ante, the raised level and the payout model drawn in every state of the ante, on both
// postflop pages (payoutform.js, amountswitch.js), and the ante's fields used as a hand uses them. small_page.mjs stands in
// for the page. Exits 1 and prints the failures.
//
//   node tests/ante_form.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { Node } from './small_page.mjs';

const [jsDir] = process.argv.slice(2);
const mod = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const [{ payoutSection }, { amountSwitch }, A, P, M] = await Promise.all(['payoutform.js', 'amountswitch.js', 'amounts.js', 'postflopform.js', 'multiwaymodel.js'].map(mod));
const { asksAnte } = await mod('payouts.js');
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
        // (A typed 0 is an answer, the same as None; a blank is not.)
        const none = anteType === 'none' || (!!anteType && ante === 0);
        try {
          const p = page({ ...fresh(), model, anteType, ante, nextAnte, nextAnteType, amounts, bigBlind: 4, sb: 2 });
          eq(`${at}: who pays the raised one is asked`, !!p.by('Raised ante from'), model === 'fgs' && none);
          eq(`${at}: no size`, p.text().includes('needed: its size, or None'), !!anteType && anteType !== 'none' && ante === '');
          eq(`${at}: not chosen is no answer`, [p.text().includes('Not said'), (() => { try { asksAnte({ anteType, ante }); return 'taken'; } catch (e) { return e.arg; } })()], [false, none || (anteType && ante !== '') ? 'taken' : 'ante']);
          const said = A.sayBlinds({ ...fresh(), anteType, ante, nextAnte, nextAnteType }, { equity: { next_level: { ante: Number(nextAnte) } } });
          eq(`${at}: sent`, [said.ante, said.ante_type], none ? [0, nextAnte > 0 && nextAnteType ? nextAnteType : undefined] : anteType && ante !== '' ? [1, anteType] : [undefined, undefined]);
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
  // A size of 0 typed: none now, and who pays the raised one is asked, first the one who would have paid. A size again: he pays both.
  const z = { ...fresh(), model: 'fgs' };
  const r = page(z);
  r.put('Ante', 'bb_blind_first'); r.put('Big blind ante', '1'); r.put('Raised ante', '2');
  eq(`${name}: with an ante the raised payer is not asked`, !!r.by('Raised ante from'), false);
  r.put('Big blind ante', '0');
  eq(`${name}: a typed 0`, [!!r.by('Raised ante from'), z.anteType, z.ante, z.nextAnteType, Number(z.nextAnte), A.sayBlinds(z, {}).ante], [true, 'bb_blind_first', 0, 'bb_blind_first', 2, 0]);
  r.put('Ante', 'bb_ante_first');
  eq(`${name}: another payer of 0`, [z.ante, z.nextAnteType, Number(z.nextAnte)], [0, 'bb_blind_first', 2]);
  r.put('Raised ante from', 'regular'); r.put('Raised ante', '0.25'); r.put('Big blind ante', '1');
  eq(`${name}: a size again`, [!!r.by('Raised ante from'), z.nextAnteType, z.nextAnte], [false, '', '']);
  // A payer without a size: said beside the field, and gone when the size is typed.
  const g = { ...fresh(), model: 'chip' };
  const q = page(g);
  q.put('Ante', 'regular');
  eq(`${name}: no size`, [q.text().includes('needed: its size, or None'), A.sayBlinds(g, {}).ante], [true, undefined]);
  q.put('Ante per player', '');
  eq(`${name}: cleared`, [q.text().includes('needed: its size, or None'), A.sayBlinds(g, {}).ante], [true, undefined]);
  q.put('Ante per player', '0');
  eq(`${name}: 0 is a size`, [q.text().includes('needed: its size, or None'), A.sayBlinds(g, {})], [false, { small_blind: 0.5, big_blind: 1, ante: 0 }]);
  q.put('Ante per player', '0.25');
  eq(`${name}: a size`, [q.text().includes('needed: its size, or None'), A.sayBlinds(g, {}).ante], [false, 0.25]);
}
// A field that does not count (the bet sizes under a whole tree of the Advanced section) cannot be typed in, a number or a text.
const { num, text, fmt } = await mod('ui.js');
eq('seconds: rounded first, then told in minutes and hours', [59.4, 59.7, 119.7, 3599.8, 7500, NaN].map(fmt.time), ['59 s', '1:00', '2:00', '1 h 0 min', '2 h 5 min', '–']);
eq('a field that is off', [num, text].map((make) => [!!make('33', { disabled: true }).disabled, !!make('33').disabled]), [[true, false], [true, false]]);
eq('forms drawn', drawn, 2 * 5 * 5 * 3 * 3 * 3 * 2);
if (bad.length) { console.error(`${bad.length} failures\n${bad.slice(0, 20).join('\n')}`); process.exit(1); }
console.log('ok');
