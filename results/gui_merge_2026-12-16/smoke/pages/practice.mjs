// Practice: no round is dealt beside a number that is not read, whichever button asks for it. The reviewed hands and the rounds are made up here: what is asked is looked at.
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const LEAK = { key: 'flop_cbet', label: 'Flop, bet', misses: 2, decisions: 5, loss_bb: 1.5 };

export async function before(t) { await t.setPaused({ myHands: false }); }

export default async function ({ $, $$, text, go, until, check, click, input, sleep, WEB, w }) {
  const rounds = [];
  const real = globalThis.fetch;
  globalThis.fetch = (url, init) => {
    if (!/practice_round/.test(String(url.href ?? url))) return real(url, init);
    const asked = JSON.parse(String(init.body));
    if (asked.hands !== 1) rounds.push(asked); // (One hand: the leaks are listed.)
    return Promise.resolve(new Response(JSON.stringify({ result: { leaks: [LEAK], items: [] } }), { status: 200, headers: { 'content-type': 'application/json' } }));
  };
  w.fetch = globalThis.fetch;
  const { handoff } = await import(pathToFileURL(path.join(WEB, 'app/js/ui.js')).href);
  handoff.review = { decisions: [], hands: 3, graded: 5 };
  await go('#/practice');
  const hands = await until(() => $('#pr-hands'), 5000);
  check('the round has its settings', hands, text('.pr-page').slice(0, 200));
  const mixAll = () => click('Mix all', $('.pr-page'));
  input(hands, '20');
  mixAll();
  check('a round is asked for', await until(() => rounds.length === 1, 3000) && rounds[0].hands === 20, JSON.stringify(rounds));
  input($('#pr-hands'), '1,5');
  for (const press of [mixAll, () => $$('.pr-page button').find((b) => /^Drill/.test(text(b)))?.click()]) { press(); await sleep(100); }
  check('none beside a number that is not read', rounds.length === 1, JSON.stringify(rounds.slice(1)));
  check('the number is as it was typed', $('#pr-hands').dataset.unread && /Use a point for decimals: 1.5/.test(text('body')), $('#pr-hands').outerHTML);
  globalThis.fetch = real;
  w.fetch = real;
}
