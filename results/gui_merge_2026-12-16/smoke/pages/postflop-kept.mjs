// Postflop: what the page keeps of a spot and what it must let go. The suggested name is saved in a new theta folder; a typed
// frequency is the one locked; after a nodelock the accuracy shown is the new solve's; under ICM no EV says "bb"; a file opened
// over a nodelocked spot leaves nothing of that spot, has its own seats, and its stack stays when the form is edited and the page
// opened again.
const spot = { board: 'Kh7d2c5s9h', pot: 10, stack: 30, oop: '99-22,A9s-A2s,KTs-K7s,QTs-Q8s', ip: 'AA-JJ,TT-22,AJs-A2s,KJs-K9s,QJs-Q9s', oopPos: 'BB', ipPos: 'CO', bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['50', 'a'] }, threads: 2 };
const put = (more) => { localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', ...spot, ...more })); localStorage.setItem('theta.postflop.handle', 'null'); };
export function before() { put({}); localStorage.setItem('theta.postflop.simView', 'false'); }

export default async function (t) {
  const { $, $$, button, text, go, until, check, click, sleep, input, dialog, toasts, toastAfter, w, SERVER } = t;
  const api = async (op, args) => { const r = await fetch(`${SERVER}api/${op}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(args) }); const j = await r.json(); if (!r.ok) throw new Error(JSON.stringify(j)); return j.result; };
  const info = await fetch(`${SERVER}api/fs/info`).then((r) => r.json());
  const idle = () => until(() => !$('.solve-bar .btn.primary').disabled, 60000);
  const solve = async () => { const n = toasts.length; click(/^Solve/, $('.solve-bar')); return toastAfter(n, /Solved|accurate|iterations/i, 60000); };
  const sideOf = (re) => $$('.pane-r .sec').map((x) => text(x)).find((x) => re.test(x)) || '';
  const exploitable = () => /Exploitable, average([\d.]+)%/.exec(sideOf(/(?:OOP|BB) game value/))?.[1];
  await go('#/postflop');
  check('solved', await solve());
  await idle();

  // ---------- the spot before makes room first ----------
  const from = t.requests.length;
  check('solved again', await solve());
  await idle();
  const asked = t.requests.slice(from).filter((x) => /postflop_close|jobs\/postflop_solve/.test(x));
  check('the spot before is closed before the next one is solved', /close/.test(asked[0] || '') && /solve/.test(asked[1] || ''), asked.join(', '));

  // ---------- a folder of its own that is not there yet ----------
  const dir = `new-${Date.now().toString(36)}`;
  click('Save…', $('.pane-r'));
  await until(() => dialog()?.querySelector('input[aria-label="File name"]'), 8000);
  input(dialog().querySelector('input[aria-label="File name"]'), `${info.workspace}/${dir}/river.theta`);
  let n = toasts.length;
  click(/^Save$/, dialog());
  await until(() => toasts.length > n, 10000);
  check('a save makes the folder of its name', /^Saved/.test(toasts.at(-1)), toasts.at(-1));

  // ---------- the frequency typed is the one locked ----------
  const share = (name) => Number(/([\d.]+)%(?:EV|\s|\d?$)/.exec(text($$('.act-btn').find((b) => b.textContent.startsWith(name))?.querySelector('.ab-f')))?.[1]);
  const first = exploitable();
  click('Set frequencies…');
  await until(() => dialog(), 4000);
  let fields = [...dialog().querySelectorAll('input.num-in')];
  // A frequency that is refused is not written over by the rest of another one.
  input(fields[1], '7,5');
  input(fields[0], '30');
  check('a refused frequency stays as typed beside another one', fields[1].dataset.unread && /Use a point for decimals: 7.5/.test(fields[1].title), fields[1].title);
  input(fields[0], '');
  input(fields[1], '80');
  check('the other actions are the hands\' to set, and no number is made up for them', fields[1].value === '80' && fields.every((x, i) => i === 1 || (x.value === '' && x.placeholder === 'by hands')), fields.map((x) => x.value || x.placeholder).join(' '));
  n = toasts.length;
  click('Nodelock and solve', dialog());
  await toastAfter(n, /solved again/, 60000);
  await idle(); await sleep(300);
  check('the typed 80 % is locked', Math.abs(share('Bet') - 80) < 0.2, text('.acts').slice(0, 120));
  // ---------- the accuracy is the new solve's ----------
  const shown = /accurate to ([\d.]+)%/.exec(text('.acc-line'))?.[1];
  check('the solve changed', exploitable() !== first, `${first} ${exploitable()}`);
  check('the accuracy line is the nodelocked solve\'s', Math.abs(Number(shown) - Number(exploitable())) < 0.006, `${shown} beside ${exploitable()}`);
  // More than 100 % is said, and nothing is locked.
  click('Set frequencies…');
  await until(() => dialog(), 4000);
  fields = [...dialog().querySelectorAll('input.num-in')];
  input(fields[1], '80'); input(fields[2], '60');
  click('Nodelock and solve', dialog());
  await sleep(200);
  check('140 % is refused with the reason', /140 %/.test(text(dialog())), text(dialog())?.slice(0, 160));
  click('Cancel', dialog());

  // Scale sets one action: a second one typed is refused, not dropped.
  click('Set frequencies…');
  await until(() => dialog(), 4000);
  [...dialog().querySelectorAll('button')].find((b) => b.textContent === 'Scale').click();
  fields = [...dialog().querySelectorAll('input.num-in')];
  input(fields[0], '30'); input(fields[1], '40');
  n = toasts.length;
  click('Nodelock and solve', dialog());
  await sleep(300);
  check('two typed under Scale: refused with the reason', !!dialog() && /one action/.test(text(dialog())) && toasts.length === n, text(dialog())?.slice(0, 200));
  [...dialog().querySelectorAll('button')].find((b) => /Least EV loss/.test(b.textContent)).click();
  click('Cancel', dialog());

  const handle = JSON.parse(localStorage.getItem('theta.postflop.handle'));

  // ---------- an action painted: the server gives what is left of each hand to the others ----------
  const sent = [];
  const fetched = globalThis.fetch;
  globalThis.fetch = (url, init) => { if (/postflop_lock$/.test(String(url)) && init?.body) sent.push(JSON.parse(init.body)); return fetched(url, init); };
  click('Paint an action…');
  await until(() => dialog(), 4000);
  const painted = [...dialog().querySelectorAll('footer button')].find((b) => /^Bet|^All-in/.test(b.textContent)).textContent;
  click(painted, dialog());
  await until(() => button('Use this range', dialog()), 8000);
  click('Clear', dialog());
  n = toasts.length;
  click('Use this range', dialog());
  await toastAfter(n, /Nodelocked/, 60000);
  globalThis.fetch = fetched;
  const lock = sent.map((x) => x.args ?? x).find((x) => x.painted);
  const root = await api('postflop_node', { handle, line: 'r:0' });
  const action = root.actions.find((a) => a.token === lock?.painted.action);
  check('painting sends the action and how often each hand takes it', lock && !lock.strategy && Object.keys(lock.painted.hands).length > 10, JSON.stringify(lock)?.slice(0, 200));
  check('painted to no hand, the action is not taken', action?.label === painted && action.frequency === 0, JSON.stringify(action));

  // ---------- a nodelock on some hands stays one on some hands ----------
  const held = async () => (await api('postflop_locks', { handle })).details.map((d) => `${d.path} ${d.kind} ${d.hands_locked} ${(d.locked_mix || []).join('/')}`).join();
  await api('postflop_lock', { handle, line: 'r:0', unlock: true, max_iterations: 0 });
  await api('postflop_lock', { handle, line: 'r:0', strategy: { KTs: [1, 0, 0] }, partial: true, max_iterations: 0 });
  const some = await held();
  await go('#/');
  await go('#/postflop');
  check('the chip says that it is some hands', await until(() => /3 hands: Check 100%/.test(text('.lk-chip')), 10000), text('.lk-chip'));
  $('.lk-x').click();
  await until(() => !$('.lk-x') && !button('Undo', $('.lk-bar')).disabled, 8000);
  check('removed', (await held()) === '', await held());
  click('Undo', $('.lk-bar'));
  await until(() => $('.lk-x'), 8000);
  check('Undo nodelocks the same hands again, not all', (await held()) === some && /partial 3/.test(some), `${some} | ${await held()}`);

  // ---------- a sweep, and a nodelock taken away ----------
  n = toasts.length;
  click('Nodelock as is');
  await toastAfter(n, /solved again/, 60000);
  await idle(); await sleep(300);
  check('before and after of the nodelock', /Before/.test(text('.pane-r')));
  n = toasts.length;
  click('Sweep', $('.pane-r'));
  await toastAfter(n, /Trust|trust/, 60000);
  await idle(); await sleep(400);
  const line = () => Number(/accurate to ([\d.]+)%/.exec(text('.acc-line'))?.[1]);
  check('after a sweep the accuracy is the last level\'s', Math.abs(line() - Number(exploitable())) < 0.006, `${line()} beside ${exploitable()}`);
  $('.lk-x').click();
  await until(() => !$('.lk-x'), 8000);
  n = toasts.length;
  click('Re-solve');
  await toastAfter(n, /Solved again/, 60000);
  await idle(); await sleep(300);
  check('solved without it: its before and after are gone', !/Before/.test(text('.pane-r')), sideOf(/Nodelock this/).slice(-160));

  // Nodelocked, and taken away in the panel: no Before / After of a nodelock that is not there.
  n = toasts.length;
  click('Nodelock as is');
  await toastAfter(n, /solved again/, 60000);
  await idle(); await sleep(300);
  check('before and after again', /Before/.test(text('.pane-r')));
  click('Nodelock…');
  await until(() => dialog(), 4000);
  n = toasts.length;
  await until(() => dialog().querySelector('[aria-label="Remove this nodelock"]'), 8000);
  dialog().querySelector('[aria-label="Remove this nodelock"]').click();
  await until(() => !$('.lk-x'), 60000);
  await sleep(400);
  dialog()?.querySelector('[aria-label=Close]')?.click();
  await idle(); await sleep(300);
  check('unlocked in the panel: before and after are gone', !/Before/.test(text('.pane-r')), sideOf(/Nodelock this/).slice(-160));

  // ---------- a file opened over it ----------
  const r = await api('postflop_solve', { board: 'Qs8d3c4h9c', pot: 22, ante: 0, stack: 61, oop_range: 'QQ,88,33,AQs,KQs,QJs,JTs,T9s,76s', ip_range: 'AA,KK,AQs,AQo,KQs,JJ,TT,T9s,65s', bets: { river: { bet: '75', raise: 'a' } }, cap: 2, accuracy: 0.5, seats: { oop: 'SB', ip: 'HJ'}, big_blind: 1 });
  await api('postflop_save', { handle: r.handle, save: `${dir}/other.theta` });
  click('Open…', $('.pane-l'));
  await until(() => dialog()?.querySelector('input[aria-label=File]'), 8000);
  input(dialog().querySelector('input[aria-label=File]'), `${dir}/other.theta`);
  click('Open', dialog().querySelector('footer'));
  check('opened', await until(() => /Q♠/.test(text('.line')) || /Q/.test(text('.line .ln-board')), 10000), text('.line'));
  await sleep(500);
  check('no accuracy of the spot before', $('.acc-line').hidden, text('.acc-line'));
  check('no before and after of the spot before', !/Before/.test(text('.pane-r')), sideOf(/Nodelock this/).slice(0, 200));
  click('Sims screen');
  check('its own seats', await until(() => /HJ vs SB 61bb/.test(text('.sm-spot')), 8000), text('.sm-spot'));
  click('Change');
  await sleep(200);
  input($('[data-arg=stack] input') || $('input[data-arg=stack]'), '90');
  check('an edited form is not the file\'s spot', await until(() => !$$('.solve-bar p.err').find((x) => /has changed/.test(x.textContent)).hidden, 6000));
  await go('#/');
  await go('#/postflop');
  await until(() => $$('.act-btn').length, 10000);
  click('Sims screen');
  await until(() => $('.sm-spot'), 8000);
  await sleep(500);
  check('the stack is the solved spot\'s, not the form\'s', /HJ vs SB 61bb/.test(text('.sm-spot')) && !/90bb/.test(text('.sm-strip')), text('.sm-spot'));
  click('Change');

  // ---------- prize money is not bb ----------
  put({ model: 'icm', payouts: '1000, 600, 400, 250', behind: '40, 30', others: '12, 55' });
  localStorage.setItem('theta.postflop.simView', 'false');
  await go('#/');
  await go('#/postflop');
  check('solved under ICM', await solve());
  await idle(); await sleep(300);
  check('game values under ICM have no bb', /(?:OOP|BB) game value[\d.,]+ \$/.test(sideOf(/(?:OOP|BB) game value/)), sideOf(/(?:OOP|BB) game value/).slice(0, 80));
  click('Sims screen');
  check('Insights under ICM has no bb', await until(() => $('.sm-why th'), 10000) && !/bb/.test(text('.sm-why th')), text('.sm-why th'));

  // ---------- a last iterate above its target, then a Re-solve that gets there ----------
  const low = await api('postflop_solve', { board: 'Qs8d3c4h9c', pot: 22, ante: 0, stack: 61, oop_range: 'QQ,88,33,AQs,KQs,QJs,JTs,T9s,76s', ip_range: 'AA,KK,AQs,AQo,KQs,JJ,TT,T9s,65s', bets: { river: { bet: '75', raise: 'a' } }, cap: 2, accuracy: 0.001, max_iterations: 5, low_memory: true, spike_guard: false, threads: 2 });
  await api('postflop_save', { handle: low.handle, save: `${dir}/low.theta` });
  put({});
  await go('#/');
  await go('#/postflop');
  click('Open…', $('.pane-l'));
  await until(() => dialog()?.querySelector('input[aria-label=File]'), 8000);
  input(dialog().querySelector('input[aria-label=File]'), `${dir}/low.theta`);
  click('Open', dialog().querySelector('footer'));
  await until(() => !dialog() && $$('.act-btn').length, 10000);
  const again = async (accuracy) => {
    const [acc, iterations] = $$('input[title^="Blank:"]');
    input(acc, accuracy); input(iterations, '5');
    const k = toasts.length;
    click('Re-solve');
    await toastAfter(k, /Solved again/, 60000);
    await idle(); await sleep(300);
    return /keeps no average strategy/.test(`${text('.pane-l')} ${text('.acc-line')} ${text('.pane-r')}`);
  };
  check('low memory above its target says why', await again('0.01'), text('.acc-line'));
  check('a Re-solve that gets there no longer says it', !(await again('60')), text('.acc-line'));

  // ---------- the nodelock panel locks once, and not when it is closed by Cancel ----------
  put({}); localStorage.setItem('theta.postflop.simView', 'false');
  await go('#/'); await go('#/postflop');
  await solve(); await idle();
  const locks = () => t.requests.filter((x) => /postflop_lock$/.test(x)).length;
  const panel = async () => { click(/^Nodelock…/); return until(() => $('.nl-apply'), 5000); };
  let had = locks();
  await panel();
  button(/^Cancel$/, $('.nl-dlg')).click();
  await sleep(1500);
  check('Cancel nodelocks nothing', locks() === had && !$('.nl-dlg'), `${locks() - had}`);
  had = locks();
  await panel();
  const apply = $('.nl-apply'); apply.click(); apply.click();
  await until(() => !$('.nl-dlg'), 30000);
  await sleep(300);
  check('a double click nodelocks once', locks() === had + 1, `${locks() - had}`);
  void w;
}
