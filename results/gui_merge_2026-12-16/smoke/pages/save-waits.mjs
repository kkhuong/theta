// A save that waits for a group of rare spots is said on the Sims screen and on the Preflop page, by one line (rarenote.js saveWaitsLine), and goes when the file
// is written. That the server waits is tested in theta-api (mc_tests.rs); here its answer is made to say so while a hand is sampled.
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { before as smallTree } from './w2-tree.mjs';

export function before(t) {
  smallTree(t);
  localStorage.setItem('theta.preflop.view', '"sims"');
}

export default async function ({ $, $$, text, go, until, check, click, WEB, w }) {
  let waits = false;
  const real = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    const answer = await real(url, init);
    if (init?.method || !/\/api\/live\/[^/]+$/.test(String(url.href ?? url))) return answer;
    return new Response(JSON.stringify({ ...await answer.json(), save_waits: waits }), { status: answer.status, headers: { 'content-type': 'application/json' } });
  };
  w.fetch = globalThis.fetch;
  const solver = await import(pathToFileURL(path.join(WEB, 'app/js/solve.js')).href);
  const SAID = /The file is saved once the rare spots being solved now are done/;
  const line = (place) => [...(place?.querySelectorAll('.rare-note[role="status"]') ?? [])].find((x) => SAID.test(text(x)));
  const isShown = (place) => { const x = line(place); return !!x && !x.hidden && !x.closest('[hidden]'); };

  await go('#/preflop');
  click(await until(() => $$('button').find((b) => /^Solve/.test(text(b)) && !b.disabled), 5000));
  check('the hand is on the Sims screen', await until(() => $$('.sm-cell').length > 0 && solver.current?.state === 'idle', 240000), text('.solve-bar'));
  const sims = $('.sm-host');
  check('nothing is said while no save waits', !isShown(sims));
  waits = true;
  const more = solver.cont(40000000, null);
  check('the Sims screen says that the save waits', await until(() => isShown(sims), 15000), text(sims).slice(0, 120));
  waits = false;
  check('and no longer once it is written', await until(() => solver.busy() && !isShown(sims), 15000));
  waits = true;
  await until(() => isShown(sims), 15000);
  check('the Preflop page has the same line', line($('.solve-bar')) && !line($('.solve-bar')).hidden);
  await solver.cancel();
  await more;
  check('nor after the solve', await until(() => !isShown(sims), 15000));
  globalThis.fetch = real;
  w.fetch = real;
}
