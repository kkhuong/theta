// A number that cannot be read never solves (js/ui.js, "what is typed and cannot be read"): on every form, every number field with "1,5" in it, and every
// button pressed while one is there. What starts work is seen at the network: nothing may be asked of the server but questions.
// A new form goes into FORMS; a new button is pressed by itself.
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"');
  localStorage.setItem('theta.preflop.show', '"setup"');
  localStorage.setItem('theta.postflop.simView', 'false');
}

const spot = { anteType: 'none', board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bunching: 'none', oop: 'AA-TT,AKs', ip: 'QQ-88,AQs', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] } };
const keep = (key, value) => localStorage.setItem(`theta.${key}`, JSON.stringify(value));
/** Name, address, what is stored first, the button that opens it there, the main button. */
const FORMS = [
  ['2-way', '#/postflop', () => keep('postflop.form', spot), null, /^Solve/],
  ['3-way', '#/multiway', null, null, /^Solve/],
  ['Tournament', '#/preflop', () => keep('preflop.kind', 'tournament'), null, /^Solve/],
  ['Cash', '#/preflop', () => keep('preflop.kind', 'cash'), null, /^Solve/],
  ['Quick MTT', '#/preflop', () => keep('preflop.kind', 'quick'), null, /^Solve/],
  ['Flop report', '#/postflop', () => keep('postflop.form', { ...spot, board: 'Kh7d2c' }), [/^Flop report/, /^Settings…$/], /^Run report/],
  ['Auto sizes', '#/autosizing', null, null, /^Run/],
  ['Bubble factors', '#/tools?tool=bubble', null, null, /^Calculate/],
  ['ICM', '#/tools?tool=icm', null, null, /^Calculate/],
  ['My hands', '#/hands', null, null, /^Review/],
  ['Play', '#/play', null, null, /^Deal/],
];
/** Starts work: a job, a hand kept in memory, a report, a tool's calculation. */
const WORK = /^POST .*\/(jobs\/|live$|report_queue|bubble_factors|icm|equity|nash|my_hands|play_new)/;

export default async function (t) {
  const { $$, text, go, until, check, sleep, dialog, closeDialogs, w } = t;
  const shown = (x) => !x.closest('[hidden]') && !x.disabled;
  const page = () => dialog() || document.getElementById('main');
  const name = (x) => x.getAttribute('aria-label') || text(x.closest('.fld')?.querySelector('.fld-l'));
  const fields = () => $$('input.num-in', page()).filter(shown);
  const type = (x, v) => { x.value = v; for (const k of ['input', 'change']) x.dispatchEvent(new w.Event(k, { bubbles: true })); };
  const marked = () => $$('[data-unread]', page()).filter(shown);
  const tidy = () => { closeDialogs(); for (const d of $$('dialog')) d.remove(); };
  // Whatever would start work is noted and not sent.
  const real = globalThis.fetch;
  let started = [];
  globalThis.fetch = (url, init) => {
    const line = `${init?.method || 'GET'} ${String(url.href ?? url)}`;
    const body = String(init?.body || '');
    if (WORK.test(line) && !/"action":"(list|result|remove|stop)"/.test(body) && !/"estimate_only":true/.test(body)) {
      started.push(`${line.replace(/^(\w+) .*\/api/, '$1 ')} ${body.slice(0, 80)}`);
      return Promise.resolve(new Response('{"error":"not in this test"}', { status: 500, headers: { 'content-type': 'application/json' } }));
    }
    return real(url, init);
  };
  w.fetch = globalThis.fetch;

  for (const [form, hash, store, open, main] of FORMS) {
    tidy();
    store?.();
    await go('#/about');
    await go(hash);
    await until(() => $$('button', page()).some((b) => main.test(text(b)) || open?.[0].test(text(b))), 8000);
    for (const way of open || []) { (await until(() => $$('button', page()).find((b) => way.test(text(b)) && shown(b)), 5000))?.click(); await sleep(300); }
    await sleep(300);
    const mainButton = () => $$('button', page()).find((b) => main.test(text(b)) && shown(b));
    if (!check(`${form}: is there`, mainButton() && fields().length, `${!!mainButton()} ${fields().length}`)) continue;

    // Every field: the text stays, is marked, and the main button starts nothing.
    const bad = [];
    const all = fields().map((x) => [name(x), fields().filter((y) => name(y) === name(x)).indexOf(x)]);
    for (const [n, nth] of all) {
      const find = () => fields().filter((y) => name(y) === n)[nth];
      if (!find()) continue;
      const was = find().value;
      type(find(), '1,5');
      await sleep(0);
      const now = find();
      if (!now || now.value !== '1,5' || now.dataset.unread === undefined) { bad.push(`${n}: shows ${now?.value}`); continue; }
      started = [];
      mainButton()?.click();
      document.activeElement.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true, cancelable: true }));
      await sleep(5);
      if (started.length) bad.push(`${n}: ${started[0]}`);
      if (!marked().length) bad.push(`${n}: the mark is gone`);
      if (find()) type(find(), was);
    }
    check(`${form}: ${all.length} fields, "1,5" stays and starts nothing`, !bad.length, bad.join('; '));

    // Every button, with a field refused.
    const wrong = [];
    const seen = new Set();
    const label = (x) => `${text(x)} ${x.getAttribute('aria-label') || ''}`.trim();
    for (let n = 0; n < 150; n++) {
      const b = $$('button', page()).filter(shown).find((x) => !seen.has(label(x)) && !x.closest('.tl-top') && !/^(Close|×|Cancel)/.test(label(x)));
      if (!b) break;
      seen.add(label(b));
      if (!fields().length) break;
      if (!marked().length) type(fields()[0], '1,5');
      started = [];
      const before = dialog();
      b.click();
      await sleep(15);
      if (started.length) wrong.push(`${label(b)}: ${started[0]}`);
      for (const d of $$('dialog')) if (d !== before) { d.close(); d.remove(); }
      if (before && !before.isConnected) break;
      if (!location.hash.startsWith(hash)) { await go(hash); await sleep(200); }
    }
    check(`${form}: ${seen.size} buttons, none starts work beside a refused number`, !wrong.length && seen.size > 1, wrong.join('; '));
  }

  // The redraws of the review, by hand.
  tidy();
  await go('#/about');
  await go('#/multiway');
  await until(() => fields().length, 5000);
  const at = (n) => fields().find((x) => name(x) === n);
  const stack = name(fields().find((x) => /^Stack of the/.test(name(x))));
  const radio = (word) => $$('[role=radio]').find((x) => text(x) === word && shown(x))?.click();
  const was = at(stack).value;
  type(at(stack), '12,5');
  radio('Chips');
  await sleep(50);
  check('3-way: a refused stack stays in the other unit', at(stack)?.value === '12,5' && at(stack).dataset.unread, at(stack)?.value);
  type(at(stack), '');
  started = [];
  $$('button', page()).find((b) => /^Solve/.test(text(b)) && shown(b)).click();
  await sleep(20);
  check('3-way: an empty stack is no 0', !started.length && /Enter a number/.test(text('.solve-bar .err')), `${started} ${text('.solve-bar .err')}`);
  type(at(stack), was);
  radio('bb');
  globalThis.fetch = real;
  w.fetch = real;
}
