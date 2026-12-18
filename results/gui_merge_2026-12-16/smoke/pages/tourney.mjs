// Quick MTT (#/preflop, the quick tournament form, tourneyform.js): players left / paid up front, a
// standard ladder (12.5 %, WSOP 15 %), a pasted lobby ladder, "Open spot file…" with a GTOW ICM spot
// (fixtures/gtow/icm/b_mid_40.json), and Solve sends exactly the spot's theta_request (MTT ICM).
import fs from 'node:fs';
import path from 'node:path';

export default async function (t) {
  const { $, $$, text, go, until, check, click, input, sleep, w, ROOT } = t;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  click('Quick MTT', $('.pane-sub'));
  check('quick form shows', await until(() => $('.qt-banner')), text('.pane-l').slice(0, 200));
  check('players left / paid up front', /left/.test(text('.qt-banner')) && /paid/.test(text('.qt-banner')), text('.qt-banner'));
  const entries = $('input[aria-label="Total entries"]');
  const pool = $('input[aria-label="Prize pool"]');
  input(entries, '1000');
  input(pool, '100000');
  check('standard ladder pays 12.5 %', await until(() => /125 paid/.test(text('.qt-ladder-info')), 10000), text('.qt-ladder-info'));
  const wsop = [...$$('.qt label.check')].find((l) => /WSOP/.test(l.textContent))?.querySelector('input');
  wsop.checked = true;
  wsop.dispatchEvent(new w.Event('change', { bubbles: true }));
  check('WSOP pays 15 %', await until(() => /150 paid/.test(text('.qt-ladder-info')), 10000), text('.qt-ladder-info'));
  check('the banner shows places paid', await until(() => /150\s*places paid/.test(text('.qt-banner')), 5000), text('.qt-banner'));
  click('Lobby ladder', $('.qt'));
  const area = await until(() => $('textarea[aria-label="Lobby payout table"]'));
  input(area, 'Place\tPrize\n1\t$5,000\n2\t$3,000\n3-4\t$1,000');
  check('pasted ladder is read', await until(() => /Lobby ladder: 4 paid, 10,000/.test(text('.qt-ladder-info')), 10000), text('.qt-ladder-info'));

  // Open spot file… with a fixture spot
  const spotText = fs.readFileSync(path.join(ROOT, 'fixtures/gtow/icm/b_mid_40.json'), 'utf8');
  const spot = JSON.parse(spotText);
  click('Open spot file…', $('.qt'));
  const fileIn = await until(() => $('input.qt-file'));
  Object.defineProperty(fileIn, 'files', { value: [new w.File([spotText], 'b_mid_40.json', { type: 'application/json' })] });
  fileIn.dispatchEvent(new w.Event('change'));
  check('the spot fills the form', await until(() => /40\s*players left/.test(text('.qt-banner')) && /112\s*places paid/.test(text('.qt-banner')), 10000), text('.qt-banner'));
  check('seats in our position names', ['LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'].every((l, i) => $$('.qt-seat .seat-n')[i]?.textContent === l), $$('.qt-seat .seat-n').map((x) => x.textContent).join(' '));
  check('every player antes (online)', $('.qt .seg[aria-label="Ante"] [aria-checked="true"]')?.textContent === 'Every player');
  check('MTT ICM over the field', /MTT ICM over the whole field \(40 left: this table \+ 34 other stacks\)/.test(text('.qt-model')), text('.qt-model'));

  const bodies = [];
  const fetch0 = globalThis.fetch;
  globalThis.fetch = w.fetch = (u, init) => { if (init?.body) bodies.push(String(init.body)); return fetch0(u, init); };
  click('Solve');
  const ok = await until(() => $$('.act-btn').length > 0, 120000);
  check('solve shows actions', ok, text('.solve-bar .err') || text('.center').slice(0, 200));
  globalThis.fetch = w.fetch = fetch0;
  const argsOf = (b) => (b?.args?.stacks ? b.args : b?.nash?.stacks ? b.nash : b?.stacks ? b : null);
  const sent = bodies.map((b) => { try { return argsOf(JSON.parse(b)); } catch { return null; } }).filter((a) => a && a.equity?.model === 'mtt_icm');
  const want = spot.theta_request.args;
  const same = sent.some((a) => ['stacks', 'big_blind', 'small_blind', 'ante', 'ante_type', 'equity'].every((k) => JSON.stringify(a[k]) === JSON.stringify(want[k])));
  check('Solve sends the spot\'s theta_request', same, sent.length ? JSON.stringify(sent[0]).slice(0, 200) : `${bodies.length} bodies`);
  await sleep(200);
}
