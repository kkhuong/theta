// What is on the app's screen for refused.mjs: the fields, buttons and choices of the page or of the dialog over it, found by what they are. Nothing is listed by hand.

/** Typed into a field: what no number field reads, and what no field with a notation of its own does. */
export const NO_NUMBER = '1,5';
export const NO_TEXT = '1,5 ?x';
/** Buttons that go away, close or end something. */
const LEAVE = /^(Close|×|Cancel|Stop|Update|Reload|Delete)/;
/** Switches that change which form is there, not how it is drawn. */
export const ANOTHER_FORM = /^(Game|Tool)$/;
/** A field that asks the server whether it is read (the sizes of a betting tree) has its answer by then, in ms. */
const SERVER_ANSWER = 320;

/** @param {any} t what harness.mjs gives a page script */
export function screenOf({ $$, text, dialog, sleep, w, input }) {
  const shown = (x) => x.isConnected && !x.closest('[hidden]') && !x.disabled;
  const page = () => dialog() || document.getElementById('main');
  const label = (x) => `${text(x)} ${x.getAttribute('aria-label') || ''}`.trim();
  const groupOf = (choice) => choice.closest('[role=radiogroup]')?.getAttribute('aria-label') || '';
  const isOn = (choice) => choice.getAttribute('aria-checked') === 'true';
  const choices = () => $$('[role=radio]', page()).filter(shown);
  const buttons = () => $$('button, [role=switch]', page()).filter((b) => shown(b) && b.getAttribute('role') !== 'radio' && !LEAVE.test(label(b)));
  /** The choices that show another part of the page. */
  const views = () => $$('[role=radio], [role=tab], summary', page()).filter((c) => shown(c) && !isOn(c) && !ANOTHER_FORM.test(groupOf(c)));
  const fields = () => $$('input[type=text]:not([readonly]), textarea:not([readonly])', page()).filter(shown);
  const nameOf = (field) => field.dataset.key || (field.getAttribute('aria-label') || text(field.closest('.fld')?.querySelector('.fld-l')) || '').replace(/ \((bb|chips|Big blinds)\)$/, '');
  const isNumber = (field) => field.classList.contains('num-in');
  const isMarked = (field) => field.dataset.unread !== undefined || field.getAttribute('aria-invalid') === 'true' || field.classList.contains('bad');
  const typedIn = (field) => Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value').get.call(field);
  /** Types what the field does not read. True: it says so. */
  async function refuse(field) {
    const wrong = isNumber(field) ? NO_NUMBER : NO_TEXT;
    input(field, wrong);
    await sleep(0);
    if (!isMarked(field) && !isNumber(field)) await sleep(SERVER_ANSWER);
    return field.isConnected && isMarked(field) && typedIn(field) === wrong;
  }
  /** The menus and checkboxes on screen: each can show other fields. `set` finds the control again, as a redraw may have put another in its place. */
  function menus() {
    const isBox = (control) => control.type === 'checkbox';
    const all = () => $$('select, input[type=checkbox]', page()).filter((x) => shown(x) && (isBox(x) || x.options.length > 1));
    const named = (control, i) => control.getAttribute('aria-label') || text(control.closest('label')) || i;
    return all().map((control, i) => {
      const name = named(control, i);
      const set = (value) => {
        const again = all().find((x, k) => named(x, k) === name);
        if (!again || value === undefined) return;
        if (isBox(again)) again.checked = value; else again.value = value;
        for (const kind of ['input', 'change']) again.dispatchEvent(new w.Event(kind, { bubbles: true }));
      };
      const now = isBox(control) ? control.checked : control.value;
      const others = isBox(control) ? [!now] : [...control.options].filter((o) => !o.disabled && o.value !== now && o.value !== '').map((o) => o.value);
      return { name, now, others, set };
    });
  }
  return {
    menus, page, label, groupOf, isOn, choices, buttons, views, fields, nameOf, isNumber, isMarked, typedIn, refuse, shown,
    /** What a button is, whichever seat or card it is for: one of them stands for all. */
    kindOf: (button) => label(button).replace(/\b(U\d+|LJ|HJ|CO|BTN|SB|BB)\b/g, 'a seat').replace(/^[2-9TJQKA][♠♥♦♣].*|^[2-9TJQKA]{2}[so]?\b.*/, 'a card').replace(/\d[\d.,]*/g, '#'),
    /** The part of the page a field stands in: the same field may be drawn in two (the spot pane, the tournament set-up). */
    partOf: (field) => { const name = field?.closest('section[aria-label], aside[aria-label]')?.getAttribute('aria-label'); return name ? `${name}: ` : ''; },
    /** A field by its name and its number among those with the same name, to be found again after a redraw. */
    keyOf: (field) => [nameOf(field), fields().filter((x) => nameOf(x) === nameOf(field)).indexOf(field)],
    at: ([name, nth]) => fields().filter((x) => nameOf(x) === name)[nth],
    choiceAt: ([name, group]) => choices().find((x) => label(x) === name && groupOf(x) === group),
    press: (name) => [...buttons(), ...views()].find((x) => label(x) === name),
  };
}
