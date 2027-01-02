// A field whose text the server reads: what is pressed before the answer waits for it, and never asks with the text before. The server's answers are held back.
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"');
  localStorage.setItem('theta.preflop.kind', '"tournament"');
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ preset: null, players: 3, stacks: [15, 12, 18], model: 'chip', left: 3, payouts: '', engine: 'full', bountyMode: 'none', anteMode: 'none', ante: 0, samples: 100000, solver: 'auto', postflop: false }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, input, key, sleep } = t;
  const labelled = (label) => $$('input, textarea, select').find((field) => field.getAttribute('aria-label') === label);
  const HELD_MS = 1200;
  /** What was asked since `hold`: [operation, its arguments]. @type {[string, any][]} */
  let asked = [];
  const answers = globalThis.fetch;
  /** Every answer of `operation` comes late. */
  const hold = (operation) => {
    asked = [];
    globalThis.fetch = async (url, init) => {
      const name = new URL(String(url)).pathname.split('/').at(-1);
      asked.push([name, init?.body ? JSON.parse(init.body) : null]);
      const answer = await answers(url, init);
      if (name === operation) await sleep(HELD_MS);
      return answer;
    };
  };
  const calls = (operation) => asked.filter(([name]) => name === operation).map(([, args]) => args);

  // ---------- Equity: two ranges ----------
  await go('#/tools?tool=equity');
  const hero = await until(() => labelled("Hero's range"), 8000);
  input(hero, 'AA');
  input(labelled("Villain's range"), 'QQ');
  await until(() => $('.tl-tile'), 15000);
  await sleep(1000);
  hold('gtow_range');
  input(hero, 'KK+,banana');
  click(/^Calculate/);
  await sleep(300);
  check('Calculate waits for the server to read the range', !calls('equity').length, JSON.stringify(calls('equity')).slice(0, 200));
  await sleep(HELD_MS + 800);
  check('a range it does not read asks nothing', !calls('equity').length && /valid/.test(text('.tl-eq')), text('.tl-eq'));
  asked = [];
  input(hero, 'KK');
  click(/^Calculate/);
  click(/^Calculate/);
  check('one that it reads is asked with', await until(() => calls('equity').length, HELD_MS + 3000) && calls('equity').every((args) => /KK/.test(args.hero) && !/AA/.test(args.hero)), JSON.stringify(calls('equity')).slice(0, 200));
  input(hero, 'JJ');
  asked = [];
  key('Enter', { ctrlKey: true }, hero);
  await sleep(200);
  check('Ctrl Enter waits too', !calls('equity').length, JSON.stringify(calls('equity')));
  check('and then asks', await until(() => calls('equity').length, HELD_MS + 3000) && /JJ/.test(calls('equity')[0].hero), JSON.stringify(calls('equity')).slice(0, 200));
  await sleep(600);
  // The page is left meanwhile: nothing is pressed on the next one.
  input(hero, 'TT');
  click(/^Calculate/);
  globalThis.fetch = answers;
  await go('#/preflop');
  await sleep(HELD_MS + 300);
  check('a page that was left presses nothing', !$$('.solve-bar button').some((shown) => /^Stop/.test(text(shown)) && !shown.hidden));

  // ---------- Preflop: the sizes of the tree ----------
  const tree = await until(() => $$('.pane-l details').find((part) => /^Betting tree/.test(text(part.querySelector('summary')))), 10000);
  tree.open = true;
  input(await until(() => labelled('Preflop tree'), 5000), 'general');
  const sizes = await until(() => labelled('3-bets: In position'), 5000);
  await sleep(600);
  hold('sizing_notation');
  input(sizes, 'banana');
  click(/^Solve/, $('.solve-bar'));
  await sleep(300);
  /** What was asked with the size that is not read; the memory of the tree is asked for by itself. */
  const solved = () => asked.filter(([name, args]) => !/^(sizing_notation|preflop_memory|spot_fingerprint)$/.test(name) && /banana/.test(JSON.stringify(args))).map(([name]) => name).join();
  check('Solve waits for the server to read a size', !solved(), solved());
  check('and says what it does not read', await until(() => /3-bets: In position: Not a sizing/.test(text('.solve-bar .err')), HELD_MS + 3000), text('.solve-bar'));
  check('nothing is solved', !solved(), solved());
  input(sizes, 'bananas');
  key('Enter', { ctrlKey: true }, sizes);
  await sleep(200);
  check('the button shows that it was pressed', $('.solve-bar [aria-busy="true"]'));
  await sleep(HELD_MS + 500);
  const why = text('.solve-bar');
  check('Ctrl Enter waits for it too', !solved() && /Not a sizing/.test(why), `${solved()} ${why}`);
  globalThis.fetch = answers;

  // ---------- the tournament form: what the page looks up by itself, one question after another ----------
  await go('#/tools');
  const kept = JSON.parse(sessionStorage.getItem('theta.preflop.qForm') ?? '{}');
  for (const storage of [sessionStorage, localStorage]) {
    storage.setItem('theta.preflop.kind', '"quick"');
    storage.setItem('theta.preflop.qForm', JSON.stringify({ ...kept, anteKind: 'none' }));
  }
  await go('#/preflop');
  const numbers = () => $$('.pane-l input.num-in').filter((field) => !field.closest('[hidden]') && field.value !== '');
  await until(() => numbers().length > 2, 8000);
  await sleep(2500);
  hold('payout_ladder');
  const [one, other] = numbers();
  input(one, one.value);
  await sleep(650); // (the clock of what it looks up by itself)
  check('the page asks for the payouts', calls('payout_ladder').length, asked.map(([name]) => name).join());
  input(other, 'abc');
  await sleep(HELD_MS + 1000);
  const later = asked.filter(([name]) => /^(mtt_stacks|preflop_memory|spot_fingerprint)$/.test(name)).map(([name]) => name).join();
  check('beside a text that is refused meanwhile it asks nothing more', other.dataset.unread && !later, `${later} | ${asked.map(([name]) => name).join()}`);
  globalThis.fetch = answers;
}
