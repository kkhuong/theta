// A number that cannot be read never solves (js/ui.js, "what is typed and cannot be read"). Nothing here is listed by hand: the pages are those of main.js, and
// their variants (every choice of every switch), dialogs, number fields and buttons are found by using them, on fresh forms and on solved spots.
//   field: a good number is taken; "1,5" stays as typed, marked; it stays through every redraw that leaves the field there (each switch and choice of the form);
//   button, and key on a solved spot: what starts work with good numbers starts nothing beside a refused one.
// A page, field or button that comes later is in it by itself. What starts work is seen at the network, and is not sent.
// pages/refused-preflop.mjs, -postflop.mjs and -others.mjs share the pages out: a new page of the app is among the others.
//   REFUSED_SAY=FILE   writes what was found: fields, buttons, faults
import fs from 'node:fs';
import path from 'node:path';

/** Every page is there, those of paused features too, and the form of Postflop has a spot that is solved in seconds. */
export async function before(t) {
  await t.setPaused({ myHands: false, playerModels: false });
  keepSmallSpot();
}
function keepSmallSpot() {
  const keep = (key, value) => localStorage.setItem(`theta.${key}`, JSON.stringify(value));
  const spot = { anteType: 'none', board: 'Kh7d2c', pot: 10, stack: 10, preset: 'simple', bunching: 'none', oop: 'AA,KQs', ip: 'QQ,AJs', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] }, maxIterations: 50, accuracy: 5 };
  keep('preflop.view', 'classic');
  keep('preflop.show', 'setup');
  keep('postflop.simView', false);
  keep('postflop.form', spot);
}

/** A job, a hand kept in memory, a report of the queue, a game, or a calculation of a tool. */
const WORK = /^POST .*\/(jobs\/|live$|report_queue|play_new|bubble_factors|icm$|equity$|nash$|my_hands)/;
const QUESTION = /"action":"(list|result|remove|stop|clear)"|"estimate_only":true/;
/** Buttons that go away, close or end something. */
const LEAVE = /^(Close|×|Cancel|Stop|Update|Reload|Delete)/;
/** Switches that change which form is there, not how it is drawn. */
const ANOTHER_FORM = /^(Game|Tool)$/;

/** @param {(page: string) => boolean} mine the pages of main.js this run looks at */
export default async function refused(t, mine) {
  const { $$, text, go, until, check, sleep, dialog, closeDialogs, w } = t;
  const shown = (x) => x.isConnected && !x.closest('[hidden]') && !x.disabled;
  const page = () => dialog() || document.getElementById('main');
  const name = (x) => x.dataset.key || (x.getAttribute('aria-label') || text(x.closest('.fld')?.querySelector('.fld-l')) || '').replace(/ \((bb|chips|Big blinds)\)$/, '');
  const fields = () => $$('input.num-in', page()).filter(shown);
  const label = (x) => `${text(x)} ${x.getAttribute('aria-label') || ''}`.trim();
  /** What a button is, whichever seat or card it is for: one of them stands for all. */
  const kindOf = (x) => label(x).replace(/\b(U\d+|LJ|HJ|CO|BTN|SB|BB)\b/g, 'a seat').replace(/^[2-9TJQKA][♠♥♦♣].*|^[2-9TJQKA]{2}[so]?\b.*/, 'a card').replace(/\d[\d.,]*/g, '#');
  const type = (x, v) => { x.value = v; for (const k of ['input', 'change']) x.dispatchEvent(new w.Event(k, { bubbles: true })); };
  const marked = (x) => x.dataset.unread !== undefined || x.getAttribute('aria-invalid') === 'true';
  const typed = (x) => Object.getOwnPropertyDescriptor(w.HTMLInputElement.prototype, 'value').get.call(x);
  const nth = (x) => fields().filter((y) => name(y) === name(x)).indexOf(x);
  const at = ([n, i]) => fields().filter((y) => name(y) === n)[i];
  const tidy = () => { closeDialogs(); for (const d of $$('dialog')) d.remove(); };
  const buttons = () => $$('button, [role=switch]', page()).filter((b) => shown(b) && b.getAttribute('role') !== 'radio' && !LEAVE.test(label(b)));
  /** The choices that show another part of the page. */
  const views = () => $$('[role=radio], [role=tab], summary', page()).filter((c) => shown(c) && !isOn(c) && !ANOTHER_FORM.test(groupOf(c)));
  const choices = () => $$('[role=radio]', page()).filter(shown);
  const groupOf = (c) => c.closest('[role=radiogroup]')?.getAttribute('aria-label') || '';
  const choice = ([l, g]) => choices().find((x) => label(x) === l && groupOf(x) === g);
  const isOn = (c) => c.getAttribute('aria-checked') === 'true';

  const real = globalThis.fetch;
  let started = [];
  let letThrough = false;
  let asked = 0; // questions on their way
  /** Until nothing is on its way any more: a button may ask the server before it starts work. */
  const quiet = async (ms = 0) => { await sleep(ms); for (let k = 0, still = 0; k < 300 && still < 3; k++) { await sleep(5); still = asked ? 0 : still + 1; } };
  globalThis.fetch = (url, init) => {
    const line = `${init?.method || 'GET'} ${String(url.href ?? url)}`;
    const body = String(init?.body || '');
    if (!letThrough && WORK.test(line) && !QUESTION.test(body)) {
      started.push(`${line.replace(/^(\w+) .*\/api/, '$1 ')} ${body.slice(0, 70)}`);
      return Promise.resolve(new Response('{"error":"not in this test"}', { status: 500, headers: { 'content-type': 'application/json' } }));
    }
    // A solve that starts closes the spot before it: here it has to stay for the next button.
    if (!letThrough && /postflop_close|fs\/delete/.test(line)) return Promise.resolve(new Response('{"result":{}}', { status: 200, headers: { 'content-type': 'application/json' } }));
    asked++;
    return real(url, init).finally(() => { asked--; });
  };
  w.fetch = globalThis.fetch;

  const lost = new Set(); // a refused text that went, or was not refused
  const sent = new Set(); // work that began beside one
  const found = new Set(); // fields
  const workers = new Set(); // buttons that start work
  const away = new Set(); // buttons that were not there again
  const pressed = new Set();
  let redraws = 0;

  /** Another choice of a switch or of a menu, and back: the form is drawn again twice. The last of each: the field it is instead of. @returns {Array<[string, () => void, () => void, string?]>} */
  const redrawsHere = () => [
    ...choices().filter((c) => !isOn(c) && !ANOTHER_FORM.test(groupOf(c))).map((c) => {
      const [to, on] = [[label(c), groupOf(c)], choices().filter((x) => groupOf(x) === groupOf(c) && isOn(x)).map((x) => [label(x), groupOf(x)])[0]];
      return [`${to[1]}: ${to[0]}`, () => choice(to)?.click(), () => on && choice(on)?.click(), c.closest('[role=radiogroup]')?.dataset.insteadOf];
    }),
    ...$$('select', page()).filter((x) => shown(x) && x.options.length > 1).map((x, i) => {
      const other = [...x.options].find((o) => !o.disabled && !o.selected && o.value !== '')?.value;
      const [was, n] = [x.value, x.getAttribute('aria-label') || i];
      const set = (v) => { const y = $$('select', page()).filter((z) => shown(z) && z.options.length > 1).find((z, k) => (z.getAttribute('aria-label') || k) === n); if (y && v !== undefined) { y.value = v; y.dispatchEvent(new w.Event('input', { bubbles: true })); y.dispatchEvent(new w.Event('change', { bubbles: true })); } };
      return [`${n}: ${other}`, () => set(other), () => set(was)];
    }),
  ];

  /** The fields of what is on screen now that were not looked at yet. */
  async function lookAtFields(where) {
    const refused = new Map(); // what each was
    for (const key of fields().map((x) => [name(x), nth(x)])) {
      const id = `${where.replace(', solved', '')} / ${key.join(' ')}`;
      if (found.has(id) || !at(key)) continue;
      found.add(id);
      const was = typed(at(key));
      // A good number is taken.
      const good = [was, at(key).placeholder, '10', '2', '50', '0.5', '200', '1000'].find((v) => {
        if (!/^[\d.]+$/.test(v || '') || !at(key)) return false;
        type(at(key), v);
        return at(key) && !marked(at(key)) && Number(at(key).value) === Number(v);
      });
      if (good === undefined) lost.add(`${id}: takes no good number`);
      if (!at(key)) continue;
      type(at(key), '1,5');
      await sleep(0);
      if (!at(key) || typed(at(key)) !== '1,5' || !marked(at(key))) lost.add(`${id}: "1,5" became ${at(key) ? typed(at(key)) : 'nothing'}`);
      else refused.set(id, [key, was]);
    }
    if (!refused.size) return;
    for (const [key] of refused.values()) if (at(key)) type(at(key), '1,5'); // (A good number in one of two fields for the same amount answered the other.)
    // All of them refused at once: through every redraw each that is there is as it was typed. (One that is away in between comes back so.)
    for (const [what, there, back, insteadOf] of redrawsHere()) {
      for (const draw of [there, back]) {
        draw();
        await quiet();
        redraws++;
        for (const [id, [key]] of refused) {
          if (key[0] === insteadOf || !at(key) || typed(at(key)) === '1,5') continue;
          lost.add(`${id}: after "${what}"${draw === back ? ' and back' : ''} it is ${typed(at(key))}`);
          type(at(key), '1,5');
        }
      }
      if (insteadOf) for (const [key] of refused.values()) if (at(key)) type(at(key), '1,5');
    }
    for (const [key, was] of refused.values()) if (at(key)) type(at(key), was);
  }

  const putAway = (before) => { for (const d of $$('dialog')) if (d !== before) { d.close(); d.remove(); } };
  /** What a person has to choose before anything starts: who posts the ante (here nobody does), and which player model. */
  async function choose() {
    for (const [menu, value] of [['Ante', () => 'none'], ['Model', (x) => [...x.options].find((o) => o.value)?.value]]) for (const x of $$(`select[aria-label="${menu}"]`, page()).filter((y) => shown(y) && y.value === '')) { x.value = value(x) ?? ''; x.dispatchEvent(new w.Event('change', { bubbles: true })); }
    for (const g of $$('[role=radiogroup]', page()).filter((y) => shown(y) && /ante/i.test(y.getAttribute('aria-label') || '') && ![...y.children].some(isOn))) [...g.children].find((c) => /^(None|No ante)$/.test(text(c)))?.click();
    await quiet();
  }
  /** The page again as it was when this was made: what a button did to the form or the storage is undone. */
  function returnTo(hash) {
    const stores = [w.localStorage, w.sessionStorage].map((s) => [s, Object.entries(s)]);
    return async () => {
      tidy();
      for (const [s, kept] of stores) { s.clear(); for (const [k, v] of kept) w.Storage.prototype.setItem.call(s, k, v); }
      for (const to of ['#/help', hash]) { location.hash = to; await sleep(5); w.dispatchEvent(new w.HashChangeEvent('hashchange')); await sleep(40); await quiet(); }
    };
  }
  const button = (l) => [...buttons(), ...views()].find((x) => label(x) === l);
  /** Presses `l` once more, which starts work, beside a refused number. */
  async function beside(where, l, before) {
    workers.add(`${where}: ${l}`);
    const f = fields()[0];
    if (!f || !button(l)) return;
    const [was, key] = [typed(f), [name(f), nth(f)]];
    type(f, '1,5');
    await sleep(0);
    started = [];
    button(l)?.click();
    await quiet(60);
    if (started.length) sent.add(`${where}, ${l} beside ${key[0]}: ${started[0]}`);
    putAway(before);
    if (at(key)) type(at(key), was);
  }
  /** The fields and buttons of a dialog that `press` opened, and of those it opens. */
  async function lookAtDialog(where, before, depth = 0) {
    const d = dialog();
    if (!d || d === before || depth > 1) return;
    await lookAtFields(where);
    const pressed = new Set();
    for (let n = 0; n < 60 && d.isConnected && d.open; n++) {
      const b = buttons().find((x) => !pressed.has(kindOf(x)));
      if (!b) break;
      const l = label(b);
      pressed.add(kindOf(b));
      started = [];
      b.click();
      await quiet(60);
      const works = started.length > 0;
      await lookAtDialog(`${where} > ${l}`, d, depth + 1);
      putAway(d);
      if (works && d.isConnected) await beside(where, l, d);
    }
  }
  /** Presses every button of a page, each from the page as it was, and the buttons that come up behind it. What starts work is pressed again beside a refused number. */
  async function press(where, here) {
    const met = new Set();
    const ways = [];
    const meet = (way) => { for (const x of [...buttons(), ...views()]) if (!met.has(kindOf(x))) { met.add(kindOf(x)); ways.push([...way, label(x)]); } };
    await here(); // (A solve may leave another screen on than the one the page opens with.)
    await choose();
    meet([]);
    while (ways.length) {
      const way = ways.shift();
      const walk = async () => { await here(); await choose(); for (const l of way.slice(0, -1)) { button(l)?.click(); await quiet(60); } };
      const l = way.at(-1);
      await walk();
      if (!button(l)) { away.add(`${where}: ${way.join(' > ')}`); continue; }
      const before = dialog();
      started = [];
      pressed.add(`${where}: ${way.join(' > ')}`);
      button(l).click();
      await quiet(60);
      if (started.length) { putAway(before); await walk(); await beside(where, l, before); continue; }
      await lookAtDialog(`${where} > ${l}`, before);
      putAway(before);
      await lookAtFields(where); // (A panel that it opened.)
      if (way.length < 3) meet(way);
    }
  }

  /** What a key starts on this page (one that goes to another page starts nothing here). */
  async function key(k) {
    const hash = location.hash;
    started = [];
    document.body.dispatchEvent(new w.KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
    await quiet(60);
    return location.hash === hash ? started[0] : null;
  }
  /** The keys of a page that start work, each pressed again beside a refused number. */
  async function pressKeys(where, here) {
    for (const k of 'abcdefghijklmnopqrstuvwxyz') {
      const fresh = async () => { await here(); await choose(); };
      await fresh();
      if (!fields().length) return;
      if (!await key(k)) continue;
      workers.add(`${where}: key ${k}`);
      await fresh();
      type(fields()[0], '1,5');
      await sleep(0);
      const began = await key(k);
      if (began) sent.add(`${where}, key ${k} beside ${name(fields()[0])}: ${began}`);
    }
  }

  const js = path.join(process.env.SMOKE_WEB || path.join(t.ROOT, 'crates/theta-server/web'), 'app/js/main.js');
  const pages = [...fs.readFileSync(js, 'utf8').matchAll(/^ {2}(\w+): \{ title: '/gm)].map((m) => m[1]).filter((p) => p !== 'help');
  check('the pages of the app are found', pages.length > 10, pages.join());
  for (const p of pages.filter(mine)) {
    const open = async () => {
      tidy();
      for (const f of fields()) type(f, '1,5'); // (They stay on the page they were typed on.)
      await go('#/help');
      await go(`#/${p}`);
      await quiet();
      for (const f of fields().filter(marked)) lost.add(`${p} / ${name(f)}: comes up refused, ${typed(f)}`);
      await choose();
    };
    await open();
    // Where a page solves a spot in seconds, the solved spot too: its panels have fields and buttons of their own.
    for (const solved of ['postflop', 'multiway'].includes(p) ? [false, true] : [false]) {
      if (solved) {
        keepSmallSpot();
        await open();
        letThrough = true;
        const done = () => t.requests.filter((r) => /DELETE \/api\/jobs/.test(r)).length;
        const had = done();
        buttons().find((b) => /^Solve/.test(text(b)) && b.matches('.primary'))?.click();
        check(`${p}: a spot is solved`, await until(() => done() > had, 90000));
        await sleep(1000);
        letThrough = false;
        await choose();
      }
      const where = solved ? `${p}, solved` : p;
      for (const s of [null, ...choices().map((c) => [label(c), groupOf(c)])].slice(0, 40)) {
        if (s) {
          if (!choice(s) || isOn(choice(s))) continue;
          choice(s).click();
          await sleep(60);
          if (ANOTHER_FORM.test(s[1])) await choose();
        }
        const form = !s || ANOTHER_FORM.test(s[1]);
        const at1 = form && s ? `${where} (${s[0]})` : where;
        const here = form && returnTo(location.hash);
        await lookAtFields(at1);
        if (here) { await press(at1, here); if (solved && !s) await pressKeys(at1, here); await here(); }
      }
    }
  }
  tidy();
  globalThis.fetch = real;
  w.fetch = real;
  const many = (set) => [...set].slice(0, 12).join('; ') + (set.size > 12 ? ` … ${set.size} in all` : '');
  if (process.env.REFUSED_SAY) fs.writeFileSync(process.env.REFUSED_SAY, Object.entries({ field: found, works: workers, lost, sent, away, pressed }).flatMap(([k, set]) => [...set].map((x) => `${k}\t${x}`)).join('\n'));
  check('number fields and redraws are found', found.size > 20 && redraws > 100, `${found.size} ${redraws}`);
  check('buttons that start work are found', workers.size > 2, many(workers));
  check('the buttons are there when the page is drawn again', away.size < pressed.size / 3, `${away.size} of ${away.size + pressed.size} were not: ${many(away)}`);
  check('"1,5" stays as typed and marked, through every redraw', !lost.size, many(lost));
  check('beside a refused number no button starts work', !sent.size, many(sent));
}
