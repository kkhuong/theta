// Every button and key of a page: what starts work with good numbers starts nothing beside a refused one. For refused.mjs.

import { DIGITS } from './work.mjs';

/** How many buttons of one dialog are pressed, how deep dialogs over dialogs are followed, and how many buttons behind one another. */
const MOST_IN_A_DIALOG = 60;
const DEEPEST_DIALOG = 1;
const LONGEST_WAY = 3;
/** A menu with more options than this is a list of names (files, sites), not of forms. How many menus behind one another are followed. */
const MOST_OPTIONS = 12;
const MENUS_BEHIND = 2;

/** @param {any} t what harness.mjs gives @param {ReturnType<import('./screen.mjs').screenOf>} screen @param {ReturnType<import('./work.mjs').watchWork>} work @param {{ lookAtFields: (where: string) => Promise<Array<[string, number]>>, takesAGoodOne: (key: [string, number], was: string) => boolean }} fieldsTest @param {any} found @param {(name: string) => boolean} mine the buttons and keys of this part */
export function buttonsOf({ $$, text, dialog, closeDialogs, sleep, untaken, w, input }, screen, work, { lookAtFields, takesAGoodOne }, found, mine) {
  const { label, kindOf, buttons, views, press, fields, keyOf, at, typedIn, page, shown, isOn } = screen;
  const closeAbove = (below) => { for (const d of $$('dialog')) if (d !== below) { d.close(); d.remove(); } };
  const closeAll = () => { closeDialogs(); for (const d of $$('dialog')) d.remove(); };
  const pressAndSee = (name) => work.startedBy(() => press(name)?.click());

  /** What a person has to choose before anything starts: who posts the ante (here nobody does), and which player model. */
  async function choose() {
    const menus = [['Ante', () => 'none'], ['Model', (menu) => [...menu.options].find((o) => o.value)?.value]];
    for (const [name, value] of menus) {
      for (const menu of $$(`select[aria-label="${name}"]`, page()).filter((x) => shown(x) && x.value === '')) { menu.value = value(menu) ?? ''; menu.dispatchEvent(new w.Event('change', { bubbles: true })); }
    }
    for (const group of $$('[role=radiogroup]', page()).filter((x) => shown(x) && /ante/i.test(x.getAttribute('aria-label') || '') && ![...x.children].some(isOn))) [...group.children].find((c) => /^(None|No ante)$/.test(text(c)))?.click();
    await work.quiet();
  }

  /** The page again as it was when this was made: what a button did to the form or the storage is undone. */
  function returnTo(hash) {
    const stores = [w.localStorage, w.sessionStorage].map((store) => [store, Object.entries(store)]);
    return async () => {
      closeAll();
      for (const [store, kept] of stores) { store.clear(); for (const [k, v] of kept) w.Storage.prototype.setItem.call(store, k, v); }
      for (const to of ['#/help', hash]) { location.hash = to; await sleep(5); w.dispatchEvent(new w.HashChangeEvent('hashchange')); await sleep(40); await work.quiet(); }
      await choose();
    };
  }

  /** Presses `name`, which starts work, beside the refused field at `key`. An edit in another field comes in between: what it looks at again must not let the button go. */
  async function beside(where, name, key, below) {
    if (!at(key) || !press(name)) return;
    const was = typedIn(at(key));
    if (screen.isNumber(at(key))) takesAGoodOne(key, was);
    if (!at(key)) return;
    await screen.refuse(at(key));
    work.watchFrom();
    const other = fields().find((x) => x !== at(key) && !screen.isMarked(x));
    if (other) input(other, typedIn(other));
    const [page, told] = [location.hash, untaken.length];
    const started = await pressAndSee(name);
    // (A button that takes the form to another page: what is solved there may go by the number that was refused here.)
    if (location.hash !== page) await work.startedBy(() => buttons().find((b) => b.matches('.primary'))?.click());
    const asked = [...started, ...(starters.has(name) ? work.askedBeside() : work.askedWith(DIGITS))];
    if (untaken.length > told && !$$('.toast-refusal, .err, .pl-problem').some((x) => shown(x) && text(x))) found.silent.add(`${where}, ${name} beside ${key[0]}: ${untaken.at(-1)}`);
    if (asked.length) found.sent.add(`${where}, ${name} beside ${key[0]}: ${asked[0]}`);
    closeAbove(below);
    await nothingLate(`${where}, ${name} beside ${key[0]}`, () => at(key) && input(at(key), was));
  }
  /** What was refused does not start once the text is mended: whoever pressed it was told that it does not. */
  async function nothingLate(what, mend) {
    const late = await work.startedBy(mend);
    if (late.length) found.sent.add(`${what}, once it was mended: ${late[0]}`);
  }

  /** The buttons that start work, by their labels: pressed beside each field that is found later too. */
  const starters = new Set();
  /** Fields that refuse a text, found while no button to press beside them was there. @type {Array<[string, number]>} */
  const untried = [];
  async function isStarter(where, name, below) {
    found.works.add(`${where}: ${name}`);
    if (fields()[0]) await beside(where, name, keyOf(fields().find(screen.isNumber) ?? fields()[0]), below);
  }
  /** Looks at the fields on screen, and presses one button that starts work beside each that refuses something. */
  async function lookAtForm(where) {
    untried.push(...await lookAtFields(where));
    await tryUntried(where, dialog());
  }
  async function tryUntried(where, below) {
    for (const key of untried.filter(at)) {
      const name = [...starters].find((x) => press(x));
      if (!name) break;
      untried.splice(untried.indexOf(key), 1);
      found.beside++;
      await beside(where, name, key, below);
    }
  }

  /** The forms that the menus and checkboxes on screen make, and those that come up behind one. @param {Set<string>} met the menus that were followed already */
  async function lookThroughMenus(where, met, depth = 0) {
    // (Those on screen now are followed from the form as it is; behind a choice only those that came up with it.)
    const here = screen.menus().filter(({ name, others }) => !met.has(name) && others.length <= MOST_OPTIONS);
    for (const { name } of here) met.add(name);
    for (const { now, others, set } of here) {
      for (const option of others) {
        set(option);
        await work.quiet(20);
        await lookAtForm(where);
        if (depth < MENUS_BEHIND) await lookThroughMenus(where, met, depth + 1);
      }
      set(now);
      await work.quiet(20);
    }
  }

  /** The fields and buttons of a dialog that a button opened, and of those it opens. */
  async function lookAtDialog(where, below, depth = 0) {
    const d = dialog();
    if (!d || d === below || depth > DEEPEST_DIALOG) return;
    await lookAtForm(where);
    const met = new Set();
    for (let n = 0; n < MOST_IN_A_DIALOG && d.isConnected && d.open; n++) {
      // (Every part opens the dialog; its buttons are shared out, as those of a page are.)
      const b = buttons().find((x) => !met.has(kindOf(x)) && (mine(`${where} ${kindOf(x)}`) || x.matches('.primary')));
      if (!b) break;
      const name = label(b);
      met.add(kindOf(b));
      // (What a main button asks for is there: the looks at the fields leave some empty.)
      if (b.matches('.primary')) for (const field of fields().filter((x) => screen.isNumber(x) && !typedIn(x))) input(field, '10');
      const works = (await work.startedBy(() => b.click())).length > 0;
      if (works) starters.add(name); // (A dialog that closes when it starts is opened again by whoever wants to press it beside its fields: tryUntried.)
      await lookAtDialog(`${where} > ${name}`, d, depth + 1);
      closeAbove(d);
      if (works && d.isConnected) { await isStarter(where, name, d); await tryUntried(where, d); }
    }
  }

  /** The number field before a button, which is most likely one it goes by; the first one where none is before it. */
  function numberNextTo(button) {
    const numbers = fields().filter(screen.isNumber);
    const before = numbers.filter((field) => button && field.compareDocumentPosition(button) & w.Node.DOCUMENT_POSITION_FOLLOWING);
    const field = before.at(-1) ?? numbers[0];
    return field && keyOf(field);
  }

  /** Presses every button of a page, each from the page as it was, and the buttons that come up behind it. @param {() => Promise<void>} here brings the page back */
  async function pressAll(where, here) {
    const met = new Set();
    const menus = new Set();
    const ways = [];
    const meet = (way) => { for (const x of [...buttons(), ...views()]) if (!met.has(kindOf(x))) { met.add(kindOf(x)); if (way.length || mine(kindOf(x)) || x.matches('.primary')) ways.push([...way, label(x)]); } };
    await here(); // (A solve may leave another screen on than the one the page opens with.)
    meet([]);
    await lookThroughMenus(where, menus);
    while (ways.length) {
      const way = ways.shift();
      const walk = async () => { await here(); for (const name of way.slice(0, -1)) { press(name)?.click(); await work.quiet(60); } };
      const name = way.at(-1);
      await walk();
      if (!press(name)) { found.away.add(`${where}: ${way.join(' > ')}`); continue; }
      const below = dialog();
      found.pressed.add(`${where}: ${way.join(' > ')}`);
      const page = location.hash;
      work.watchFrom();
      if ((await pressAndSee(name)).length) { starters.add(name); closeAbove(below); await walk(); await isStarter(where, name, below); continue; }
      // What asks the server something, or goes to another page, does neither with a number that is no longer on the screen.
      if ((work.askedSomething() || location.hash !== page) && fields().some(screen.isNumber)) {
        await walk();
        const field = press(name) && numberNextTo(press(name));
        if (field) await beside(where, name, field, below);
        await walk();
        press(name)?.click();
        await work.quiet(60);
      }
      await lookAtDialog(`${where} > ${name}`, below);
      closeAbove(below);
      await lookAtForm(where); // (A panel that it opened.)
      await lookThroughMenus(where, menus);
      if (way.length < LONGEST_WAY) meet(way);
    }
  }

  /** What a key starts on this page (one that goes to another page starts nothing here). */
  async function startedByKey(key) {
    const hash = location.hash;
    const started = await work.startedBy(() => document.body.dispatchEvent(new w.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })));
    return location.hash === hash ? started[0] : undefined;
  }
  /** The keys of a page that start work, each pressed again beside a refused number. */
  async function pressKeys(where, here) {
    for (const key of 'abcdefghijklmnopqrstuvwxyz') {
      if (!mine(`key ${key}`)) continue;
      await here();
      if (!await startedByKey(key)) continue;
      found.works.add(`${where}: key ${key}`);
      await here();
      const field = fields().find(screen.isNumber);
      await screen.refuse(field);
      const began = await startedByKey(key);
      if (began) found.sent.add(`${where}, key ${key} beside ${screen.nameOf(field)}: ${began}`);
      await nothingLate(`${where}, key ${key} beside ${screen.nameOf(field)}`, () => input(field, '1'));
    }
  }
  return { choose, closeAll, returnTo, lookAtForm, lookAtDialog, lookThroughMenus, tryUntried, pressAll, pressKeys };
}
