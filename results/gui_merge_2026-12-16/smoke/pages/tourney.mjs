// Quick MTT (#/preflop, the quick tournament form, tourneyform.js): players left / paid up front, a
// standard ladder (12.5 %, WSOP 15 %), a pasted lobby ladder, "Open spot file…" with GTOW ICM spots (the
// shortest table and the MTT spot with the fewest players left; every expectation read from the spot file, so a
// rebuilt fixture cannot break the page), a seat fewer keeps the BB's side, and Solve sends exactly the MTT
// spot's theta_request.
import fs from 'node:fs';
import path from 'node:path';

export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
}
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

  // The spot files (fixtures/gtow/icm/README.md) and what each one must put on screen.
  const dir = path.join(ROOT, 'fixtures/gtow/icm');
  const spots = fs.readdirSync(dir).filter((f) => f.endsWith('.json') && f !== 'spots.json').sort()
    .map((file) => { const body = fs.readFileSync(path.join(dir, file), 'utf8'); return { file, body, spot: JSON.parse(body) }; });
  const byLeft = (a, b) => a.spot.stage.players_left - b.spot.stage.players_left;
  const tableSize = (x) => x.spot.table.players.length;
  const mtt = spots.filter((x) => x.spot.theta_request.args.equity.model === 'mtt_icm').sort(byLeft)[0];
  const short = [...spots].sort((a, b) => tableSize(a) - tableSize(b) || byLeft(a, b))[0];
  const ANTE = { bb_ante: 'BB ante', per_player: 'Every player' };
  const bannerNumbers = () => $$('.qt-banner .qt-n').map((x) => Number(x.textContent.replace(/[^\d.]/g, '')));
  const same = (x, y) => JSON.stringify(x) === JSON.stringify(y);

  async function openSpot({ file, body, spot }) {
    click('Open spot file…', $('.qt'));
    const fileIn = await until(() => $('input.qt-file'));
    Object.defineProperty(fileIn, 'files', { value: [new w.File([body], file, { type: 'application/json' })] });
    fileIn.dispatchEvent(new w.Event('change'));
    const s = spot.stage;
    const a = spot.theta_request.args;
    const n = tableSize({ spot });
    const others = a.equity.other_stacks?.length || 0;
    check(`${file}: the spot fills the form (${s.players_left} left, ${s.places_paid} paid, ${s.entries} entries)`,
      await until(() => same(bannerNumbers(), [s.players_left, s.places_paid, s.entries]), 10000), text('.qt-banner'));
    const seats = $$('.qt-seat .seat-n').map((x) => x.textContent);
    check(`${file}: ${n} seats in our position names`, same(seats, spot.table.players.map((p) => p.pos)), seats.join(' '));
    const stacks = $$('.qt-seat input').map((x) => Number(x.value));
    check(`${file}: the table's stacks`, same(stacks, a.stacks), stacks.join(' '));
    const ante = $('.qt .seg[aria-label="Ante"] [aria-checked="true"]')?.textContent;
    check(`${file}: the ante (${s.ante_kind || 'none'})`, ante === (a.ante > 0 ? ANTE[s.ante_kind] : 'None'), ante);
    const line = text('.qt-model');
    const want = a.equity.model === 'mtt_icm'
      ? `MTT ICM over the whole field (${s.players_left} left: this table + ${others} other stacks)`
      : `ICM over this final table (${s.players_left} left`;
    check(`${file}: ${a.equity.model === 'mtt_icm' ? 'MTT ICM over the field' : 'ICM at a final table'}`, line.includes(want), line);
  }

  // The shortest table: seat names, ante, model; then a seat fewer drops the first seat and keeps the BB's side.
  await openSpot(short);
  if (tableSize(short) > 2) {
    const before = $$('.qt-seat input').map((x) => Number(x.value));
    const sel = $('.qt select[aria-label="Players at the table"]');
    sel.value = String(before.length - 1);
    sel.dispatchEvent(new w.Event('change', { bubbles: true }));
    await sleep(200);
    const after = $$('.qt-seat input').map((x) => Number(x.value));
    const seats = $$('.qt-seat .seat-n').map((x) => x.textContent);
    check('a seat fewer drops the first seat, the BB keeps its stack', same(after, before.slice(1)) && seats[seats.length - 1] === 'BB', `${before.join(' ')} -> ${after.join(' ')} (${seats.join(' ')})`);
  }

  // The MTT spot with the fewest left, solved: the request is the spot's theta_request.
  const spot = mtt.spot;
  await openSpot(mtt);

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
  const sends = sent.some((a) => ['stacks', 'big_blind', 'small_blind', 'ante', 'ante_type', 'equity'].every((k) => same(a[k], want[k])));
  check(`Solve sends ${mtt.file}'s theta_request`, sends, sent.length ? JSON.stringify(sent[0]).slice(0, 200) : `${bodies.length} bodies`);
  await sleep(200);
}
