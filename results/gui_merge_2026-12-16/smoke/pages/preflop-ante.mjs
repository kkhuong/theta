// The Preflop page's Tournament form, FGS with raised blinds: nothing about an ante is assumed.
const sent = [];
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"');
  localStorage.setItem('theta.preflop.kind', '"tournament"');
  localStorage.setItem('theta.preflop.tForm', 'null');
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep, input, w } = t;
  const real = w.fetch;
  w.fetch = globalThis.fetch = (url, init) => {
    if (init?.body) { try { const a = JSON.parse(init.body); sent.push(a.args ?? a); } catch { /* not a question */ } }
    return real(url, init);
  };
  const sel = (label) => $$('.pane-l select').find((x) => x.getAttribute('aria-label') === label);
  await go('#/preflop');
  await until(() => t.button('Solve'));
  input(sel('Players at the table'), '3');
  await sleep(200);
  click('Solve');
  check('a new form: who posts the ante is asked', await until(() => /Nobody is said to post the ante/.test(text('.solve-bar')), 5000), text('.solve-bar').slice(0, 200));
  click('BB ante', $('.pane-l .seg[aria-label="Ante"]'));
  await sleep(200);
  input($$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Ante'), '1');
  click('FGS', $('.pane-l .seg[aria-label="Payout model"]'));
  await sleep(300);
  // The blinds go up with no ante now: the new ante's size and who posts it are asked, nothing is assumed.
  const el = (label) => $$('.pane-l input').find((x) => x.getAttribute('aria-label') === label);
  const says = async (re) => { click('Solve'); return until(() => re.test(text('.solve-bar')), 5000); };
  const raise = $$('.pane-l label.check').find((l) => /Increase the blinds/.test(l.textContent)).querySelector('input');
  if (!raise.checked) raise.click();
  input(el('At depth'), '1');
  input(el('New ante'), '');
  check('the new ante: its size is asked', await says(/the new ante is not given/), text('.solve-bar').slice(0, 200));
  click('None', $('.pane-l .seg[aria-label="Ante"]'));
  await sleep(300);
  check('None now: who posts the new one is shown', sel('Who posts the new ante')?.value === 'bb_blind_first', sel('Who posts the new ante')?.value);
  input(el('New ante'), '2');
  input(sel('Who posts the new ante'), '');
  await sleep(300);
  check('another payer: the size is asked again', el('New ante').value === '', el('New ante').value);
  input(el('New ante'), '2');
  check('nobody posts it: asked', await says(/nobody is said to pay/), text('.solve-bar').slice(0, 200));
  input(sel('Who posts the new ante'), 'bb_blind_first');
  await sleep(300);
  click('Solve');
  await until(() => !/nobody is said to pay/.test(text('.solve-bar')), 5000);
  const nash = () => sent.filter((x) => x.equity?.next_level).at(-1);
  await until(nash, 20000);
  check('and goes out', nash()?.ante === 0 && nash()?.ante_type === 'bb_blind_first' && nash()?.equity.next_level.ante === 200, JSON.stringify([nash()?.ante, nash()?.ante_type, nash()?.equity.next_level]));
}
