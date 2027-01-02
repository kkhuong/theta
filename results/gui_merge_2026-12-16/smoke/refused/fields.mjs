// The fields of the form on screen: a good text is taken, a refused one stays as typed and marked through every redraw. For refused.mjs.
import { ANOTHER_FORM, NO_NUMBER, NO_TEXT } from './screen.mjs';
import { DIGITS } from './work.mjs';

/** DIGITS in the sizes fields take. */
const GOOD_NUMBERS = ['713.1', '71.31', '7.131', '7131', '0.7131'];
const OTHER_GOOD_NUMBERS = ['10', '2', '50', '0.5', '200', '1000'];
/** The app asks a moment after an edit, in ms. */
const ASKED_BY_THEN = 600;

/** @param {any} t what harness.mjs gives @param {ReturnType<import('./screen.mjs').screenOf>} screen @param {ReturnType<import('./work.mjs').watchWork>} work @param {any} found what the run found @param {(id: string) => boolean} mine the fields of this part */
export function fieldsOf({ $$, input, text, untaken, w }, screen, work, found, mine) {
  const { at, typedIn, isMarked, isNumber } = screen;
  const wrongFor = (field) => (isNumber(field) ? NO_NUMBER : NO_TEXT);

  /** Another choice of a switch or of a menu, and back: the form is drawn again twice. `insteadOf`: the field a choice stands for.
   *  @returns {Array<{ what: string, there: () => void, back: () => void, insteadOf?: string }>} */
  function redraws() {
    const { choices, label, groupOf, isOn, choiceAt } = screen;
    const bySwitch = choices().filter((c) => !isOn(c) && !ANOTHER_FORM.test(groupOf(c))).map((c) => {
      const [to, now] = [[label(c), groupOf(c)], choices().filter((x) => groupOf(x) === groupOf(c) && isOn(x)).map((x) => [label(x), groupOf(x)])[0]];
      return { what: `${to[1]}: ${to[0]}`, there: () => choiceAt(to)?.click(), back: () => now && choiceAt(now)?.click(), insteadOf: c.closest('[role=radiogroup]')?.dataset.insteadOf };
    });
    const byMenu = screen.menus().filter((menu) => menu.others.length).map(({ name, now, others: [other], set }) => ({ what: `${name}: ${other}`, there: () => set(other), back: () => set(now) }));
    // (A row more: "Add rule", "Add player".)
    const byAdding = screen.buttons().filter((b) => /^Add (?!to )/.test(label(b))).map(label).map((name) => ({ what: name, there: () => screen.press(name)?.click(), back: () => {} }));
    return [...bySwitch, ...byMenu, ...byAdding];
  }

  /** Whether a good number is taken by the number field at `key`; the first that is stays in it. */
  const takesAGoodOne = (key, was) => [...GOOD_NUMBERS, was, at(key).placeholder, ...OTHER_GOOD_NUMBERS].some((number) => {
    if (!/^[\d.]+$/.test(number || '') || !at(key)) return false;
    input(at(key), number);
    return at(key) && !isMarked(at(key)) && Number(at(key).value) === Number(number);
  });

  /** All of them refused at once: through every redraw each one that is there is as it was typed. (One that is away in between comes back so.) */
  async function throughEveryRedraw(refused) {
    const refuseAll = () => { for (const { key } of refused.values()) if (at(key)) input(at(key), wrongFor(at(key))); };
    // What goes by these numbers, seen while all are good: beside refused ones it is not asked at all, with a default or a 0 as little as with the number before.
    work.watchFrom();
    for (const { key, was } of refused.values()) if (at(key) && isNumber(at(key))) takesAGoodOne(key, was);
    await work.quiet(ASKED_BY_THEN);
    const goByThem = work.carriers();
    work.watchFrom();
    refuseAll(); // (A good number in one of two fields for the same amount answered the other.)
    for (const { what, there, back, insteadOf } of redraws()) {
      for (const draw of [there, back]) {
        work.doing = `${what}${draw === back ? ' and back' : ''}`;
        draw();
        await work.quiet();
        found.redraws++;
        for (const [id, { key }] of refused) {
          if (key[0] === insteadOf || !at(key) || typedIn(at(key)) === wrongFor(at(key))) continue;
          found.lost.add(`${id}: after "${what}"${draw === back ? ' and back' : ''} it is ${typedIn(at(key))}`);
          input(at(key), wrongFor(at(key)));
        }
      }
      if (insteadOf) refuseAll();
    }
    await work.quiet(ASKED_BY_THEN);
    work.doing = '';
    for (const line of work.askedOf(goByThem)) found.sent.add(`${[...refused.keys()].join(', ')} refused: asked all the same, ${line}`);
    for (const line of work.askedWith(DIGITS)) found.sent.add(`${[...refused.keys()][0]} and others refused: asked with the number before, ${line}`);
  }

  /** The fields on screen that were not looked at yet. Returns the keys of those that refuse a text. */
  async function lookAtFields(where) {
    const refused = new Map();
    for (const key of screen.fields().map(screen.keyOf)) {
      const id = `${where.replace(', solved', '')} / ${screen.partOf(at(key))}${key.join(' ')}`;
      if (!mine(id) || found.fields.has(id) || found.others.has(id) || !at(key)) continue;
      const [was, number] = [typedIn(at(key)), isNumber(at(key))];
      if (number && !takesAGoodOne(key, was)) found.lost.add(`${id}: takes no good number`);
      if (!at(key)) continue;
      const says = await screen.refuse(at(key));
      // (A name, a path or a search takes any text: no field of this test.)
      if (!number && !says) { found.others.add(id); if (at(key)) input(at(key), was); continue; }
      found.fields.add(id);
      if (number && says) {
        const told = untaken.length;
        at(key).dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
        await work.quiet();
        if (untaken.length > told && !$$('.toast-refusal').some(text)) found.silent.add(`${id}, Enter: ${untaken.at(-1)}`);
      }
      if (says) refused.set(id, { key, was });
      else found.lost.add(`${id}: "${NO_NUMBER}" became ${at(key) ? typedIn(at(key)) : 'nothing'}`);
    }
    if (refused.size) await throughEveryRedraw(refused);
    for (const { key, was } of refused.values()) if (at(key)) input(at(key), was);
    return [...refused.values()].map((x) => x.key);
  }
  return { lookAtFields, takesAGoodOne };
}
