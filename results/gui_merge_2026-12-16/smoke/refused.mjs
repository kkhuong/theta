// A text that cannot be read never solves (js/refusals.js). Nothing here is listed by hand: the pages are those of main.js, and their variants (every choice of every
// switch), dialogs, fields and buttons are found by using them, on fresh forms and on solved spots.
//   field: each that says of a text that it is wrong, a number field or one with a notation of its own (sizes, blinds, a board). A good number is taken; a wrong text stays
//     as typed, marked, through every redraw that leaves the field there (each switch and choice of the form);
//   button, and key on a solved spot: what starts work with good numbers starts nothing beside a refused text, whichever field has it.
// A page, field or button that comes later is in it by itself. What starts work is seen at the network, and is not sent.
// The dialogs of a solved full tree are in the Hand menu: pages/refused-hand.mjs solves one and goes through that menu with the same eyes (`lookingAt`).
// refused/: screen.mjs (what is there), work.mjs (the network), fields.mjs, buttons.mjs. pages/refused-*.mjs share the pages out: a new page of the app is among the others.
//   REFUSED_SAY=FILE   writes what was found: fields, buttons, faults
import fs from 'node:fs';
import path from 'node:path';
import { buttonsOf } from './refused/buttons.mjs';
import { fieldsOf } from './refused/fields.mjs';
import { ANOTHER_FORM, screenOf } from './refused/screen.mjs';
import { DIGITS, digitsOf, watchWork } from './refused/work.mjs';

/** Pages that solve a spot in seconds: their solved spot is looked at too, its panels have fields and buttons of their own. */
const SOLVES_A_SPOT = ['postflop', 'multiway'];
/** The longest such a solve may take, in ms. */
const SOLVE_LIMIT = 90000;
const MOST_VARIANTS = 40;

/** Every page is there, those of paused features too, and the form of Postflop has a spot that is solved in seconds. */
export async function before(t) {
  await t.setPaused({ myHands: false, playerModels: false });
  localStorage.setItem('theta.tracker.offered', 'true');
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

/** Shares fields, buttons and keys out between the parts of a page, by their names: each is in exactly one. @param {{ number: number, of: number }} part */
const inPart = ({ number, of }) => (name) => [...name].reduce((sum, letter) => (sum * 31 + letter.codePointAt(0)) % 1000003, 7) % of === number - 1;

/** The pages of the app, as main.js lists them; Help has no form. */
function pagesOfTheApp(t) {
  const main = path.join(process.env.SMOKE_WEB || path.join(t.ROOT, 'crates/theta-server/web'), 'app/js/main.js');
  return [...fs.readFileSync(main, 'utf8').matchAll(/^ {2}(\w+): \{ title: '/gm)].map((m) => m[1]).filter((page) => page !== 'help');
}

/** What looks at the screen, presses and watches the network, and what it found. `report` says it. */
export function lookingAt(t) {
  const { check } = t;
  const found = {
    fields: new Set(), others: new Set(), // those that refuse a text, and those that take any
    works: new Set(), pressed: new Set(), away: new Set(), // buttons: that start work, that were pressed, that were not there again
    silent: new Set(), // the presses that did nothing and said nothing
    lost: new Set(), sent: new Set(), // the faults: a refused text that went or was not refused, and work that began beside one
    redraws: 0, beside: 0,
  };
  const screen = screenOf(t);
  const work = watchWork(t);
  work.isOnScreen = () => screen.fields().some((field) => !screen.isMarked(field) && digitsOf(screen.typedIn(field)) === DIGITS);
  work.isBeside = () => screen.fields().some(screen.isMarked);
  const mine = inPart(t.part);
  const act = buttonsOf(t, screen, work, fieldsOf(t, screen, work, found, mine), found, mine);
  const many = (set) => [...set].slice(0, 12).join('; ') + (set.size > 12 ? ` … ${set.size} in all` : '');
  /** @param {{ fields: number, redraws: number, beside: number }} least as many are found in all parts together */
  function report({ fields, redraws, beside }) {
    act.closeAll();
    work.stop();
    if (process.env.REFUSED_SAY) fs.writeFileSync(process.env.REFUSED_SAY, Object.entries(found).flatMap(([kind, set]) => (set instanceof Set ? [...set].map((x) => `${kind}\t${x}`) : [`${kind}\t${set}`])).join('\n'));
    check('fields that refuse a text, and redraws, are found', found.fields.size * t.part.of > fields && found.redraws * t.part.of > redraws && found.beside * t.part.of > beside, `${found.fields.size} ${found.redraws} ${found.beside}`);
    check('a refused text stays as typed and marked, through every redraw', !found.lost.size, many(found.lost));
    check('beside a refused text nothing starts work', !found.sent.size, many(found.sent));
    check('who presses something that is refused is told', !found.silent.size, many(found.silent));
  }
  return { found, screen, work, act, mine, many, report };
}

/** @param {(page: string) => boolean} isMyPage the pages of main.js this run looks at */
export default async function refused(t, isMyPage) {
  const { text, go, until, check, sleep } = t;
  const { found, screen, work, act, many, report } = lookingAt(t);

  async function open(page) {
    act.closeAll();
    for (const field of screen.fields().filter(screen.isNumber)) await screen.refuse(field); // (They stay on the page they were typed on.)
    await go('#/help');
    await go(`#/${page}`);
    await work.quiet();
    for (const field of screen.fields().filter(screen.isMarked)) found.lost.add(`${page} / ${screen.nameOf(field)}: comes up refused, ${screen.typedIn(field)}`);
    await act.choose();
  }
  async function solve(page) {
    keepSmallSpot();
    await open(page);
    work.letThrough = true;
    // (Begun, and its Stop gone again: the server keeps a solve that is over for other tabs.)
    const begun = () => t.requests.filter((r) => /POST \/api\/jobs\/postflop_solve/.test(r)).length;
    const had = begun();
    const runs = () => t.$$('.solve-bar button').some((b) => /^Stop/.test(text(b)) && !b.hidden);
    screen.buttons().find((b) => /^Solve/.test(text(b)) && b.matches('.primary'))?.click();
    check(`${page}: a spot is solved`, await until(() => begun() > had && !runs(), SOLVE_LIMIT));
    await sleep(1000);
    work.letThrough = false;
    await act.choose();
  }
  /** The form on screen, and each that a choice of its switches makes of it. */
  async function lookAtVariants(where, solved) {
    const variants = [null, ...screen.choices().map((c) => [screen.label(c), screen.groupOf(c)])].slice(0, MOST_VARIANTS);
    for (const variant of variants) {
      const anotherForm = !!variant && ANOTHER_FORM.test(variant[1]);
      if (variant) {
        const choice = screen.choiceAt(variant);
        if (!choice || screen.isOn(choice)) continue;
        choice.click();
        await sleep(60);
        if (anotherForm) await act.choose();
      }
      const name = anotherForm ? `${where} (${variant[0]})` : where;
      if (variant && !anotherForm) { await act.lookAtForm(name); continue; }
      const here = act.returnTo(location.hash);
      await act.pressAll(name, here);
      if (solved && !variant) await act.pressKeys(name, here);
      await here();
      await act.lookAtForm(name);
    }
  }

  const pages = pagesOfTheApp(t);
  check('the pages of the app are found', pages.length > 10, pages.join());
  for (const page of pages.filter(isMyPage)) {
    await open(page);
    await lookAtVariants(page, false);
    if (!SOLVES_A_SPOT.includes(page)) continue;
    await solve(page);
    await lookAtVariants(`${page}, solved`, true);
  }
  check('buttons are found and pressed', found.pressed.size > 2, many(found.pressed));
  check('the buttons are there when the page is drawn again', found.away.size < found.pressed.size / 2, `${found.away.size} of ${found.away.size + found.pressed.size} were not: ${many(found.away)}`);
  report({ fields: 20, redraws: 100, beside: 20 });
}
