// Writing over a file: Save in place asks nothing, every other way to a file that is there asks once, and both answers do what they say. A push / fold hand, a
// 2-way spot and its exports, against the files themselves.
import { pathToFileURL } from 'node:url';

export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"');
}

export default async function (t) {
  const { go, until, check, click, dialog, input, SERVER, WEB } = t;
  const load = (name) => import(pathToFileURL(`${WEB}app/js/${name}.js`).href);
  const [{ run, live, fs }, { runJob }, files] = await Promise.all(['api', 'ui', 'files'].map(load));
  await go('#/');
  const info = await fs.info();
  const at = (name) => `${info.workspace}${info.separator}over-${Date.now().toString(36)}-${name}`;
  const textOf = (path) => fetch(`${SERVER}api/fs/download?path=${encodeURIComponent(path)}`).then((r) => r.text());

  /** Does `what`; answers the questions it asks with `answer` (a button's text). Resolves to how many there were, and the fault. */
  async function asked(what, answer = 'Replace') {
    let questions = 0; let over = false; let fault = null; let value = null;
    const done = what().then((v) => { value = v; }, (e) => { fault = e; }).finally(() => { over = true; });
    while (!over) {
      await t.sleep(30);
      if (dialog() && /Replace the file\?/.test(dialog().textContent)) { questions++; click(answer, dialog().querySelector('footer')); }
    }
    await done;
    return { questions, fault, value };
  }

  // ---------- a 2-way spot ----------
  const spot = { board: 'Ks7h2d4c9s', pot: 10, stack: 20, ante: 0, oop_range: 'AA,KK,QJs', ip_range: 'QQ,AK', accuracy: 1, max_iterations: 200, device: 'cpu' };
  const { handle } = await run('postflop_solve', spot);
  const tree = at('tree.theta');
  let r = await asked(() => run('postflop_save', { handle, save: tree }));
  check('a new file: no question', r.questions === 0 && !r.fault, r.fault?.message);
  r = await asked(() => run('postflop_save', { handle, save: tree, overwrite: true }));
  check('in place: no question', r.questions === 0 && !r.fault, r.fault?.message);

  r = await asked(() => run('postflop_save', { handle, save: tree, overwrite: false }), 'Cancel');
  check('a no is a no, over a solve too', r.questions === 1 && r.fault?.code === 'stopped', `${r.questions} ${r.fault?.message}`);

  const notes = at('notes.theta');
  await fs.write(notes, 'mine');
  r = await asked(() => run('postflop_save', { handle, save: notes }), 'Cancel');
  check('another file asks, and Cancel leaves it', r.questions === 1 && r.fault?.code === 'stopped' && await textOf(notes) === 'mine', `${r.questions} ${r.fault?.message}`);
  check('the spot is still open', !!(await run('postflop_node', { handle, line: '' })).path !== undefined);
  r = await asked(() => run('postflop_save', { handle, save: notes }));
  check('Replace writes it', r.questions === 1 && !r.fault && await textOf(notes) !== 'mine', `${r.questions} ${r.fault?.message}`);

  // ---------- a solve with a file that is there: asked before it starts ----------
  const kept = at('kept.theta');
  await fs.write(kept, 'mine');
  let started = false;
  r = await asked(() => runJob('postflop_solve', { ...spot, save: kept }, () => { started = true; }).promise, 'Cancel');
  check('a job asks before it solves', r.questions === 1 && r.fault?.code === 'stopped' && !started && await textOf(kept) === 'mine', `${r.questions} ${started} ${r.fault?.message}`);
  r = await asked(() => runJob('postflop_solve', { ...spot, save: kept }).promise);
  check('and solves after a yes', r.questions === 1 && !r.fault && !!r.value?.handle && await textOf(kept) !== 'mine', `${r.questions} ${r.fault?.message}`);

  // ---------- a file named inside another argument ----------
  const hand = { stacks: [1000, 1000, 1000], big_blind: 100, small_blind: 50, ante: 0, iterations: 5 };
  const grid = at('range.csv');
  await fs.write(grid, 'mine');
  r = await asked(() => run('nash', { ...hand, export: { format: 'csv', file: grid, action: 1 } }));
  check('an export inside a solve asks', r.questions === 1 && !r.fault && await textOf(grid) !== 'mine', `${r.questions} ${r.fault?.message}`);

  const [one, two] = [at('one.txt'), at('two.csv')];
  await fs.write(one, 'mine');
  await fs.write(two, 'mine');
  r = await asked(() => run('nash', { ...hand, save: one, export: { format: 'csv', file: two, action: 1 } }), 'Cancel');
  check('two files: the first no ends it', r.questions === 1 && await textOf(one) === 'mine' && await textOf(two) === 'mine', `${r.questions}`);
  r = await asked(() => run('nash', { ...hand, save: one, export: { format: 'csv', file: two, action: 1 } }));
  check('two files: both are asked for', r.questions === 2, `${r.questions} ${r.fault?.message}`);

  // ---------- a live hand, and the page's own text files ----------
  const session = await live.create(hand);
  await until(async () => (await live.status(session)).state === 'idle', 20000);
  const live1 = at('live.theta');
  await fs.write(live1, 'mine');
  r = await asked(() => live.save(session, { path: live1 }), 'Cancel');
  check('a live hand asks', r.questions === 1 && await textOf(live1) === 'mine', `${r.questions} ${r.fault?.message}`);
  r = await asked(() => fs.write(live1, 'new'));
  check('a text asks', r.questions === 1 && await textOf(live1) === 'new', `${r.questions} ${r.fault?.message}`);
  await live.close(session);

  // ---------- the Save dialog has asked already ----------
  const named = files.saveDialog({ kind: 'postflop', name: 'over', write: async () => {} }); // (It is written below, to count the questions.)
  await until(() => dialog()?.querySelector('input[aria-label="File name"]'), 8000);
  input(dialog().querySelector('input[aria-label="File name"]'), tree);
  click('Save', dialog().querySelector('footer'));
  await until(() => /exists already/.test(dialog()?.textContent || ''), 5000);
  check('Save as over a solve asks in the dialog', /exists already/.test(dialog()?.textContent || ''));
  click('Replace', dialog().querySelector('footer'));
  const target = await named;
  r = await asked(() => run('postflop_save', { handle, save: target.path, overwrite: target.overwrite }));
  check('and not a second time', target.overwrite === true && r.questions === 0 && !r.fault, `${target.overwrite} ${r.questions}`);
  await run('postflop_close', { handle: 'all' });
  for (const path of [tree, notes, kept, grid, live1]) await fs.remove(path);
}
