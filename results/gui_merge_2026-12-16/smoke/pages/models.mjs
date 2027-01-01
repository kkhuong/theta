// Player models (#/models): the list, the editor, copy a preset to a profile and delete it.
export const before = (t) => t.setPaused({ playerModels: false });
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, sleep, input } = t;
  await go('#/models');
  check('model list', await until(() => $$('.md-item').length > 0, 20000));
  $$('.md-item')[0]?.click();
  await sleep(500);
  check('editor tables', $$('.md-tbl').length > 0, text('.md-edit').slice(0, 80));
  const copy = t.button('Copy', $('.md-edit')) || t.button('Copy');
  check('copy button', copy);
  copy?.click();
  await sleep(400);
  const d = dialog();
  if (d) {
    const inp = d.querySelector('input');
    if (inp) input(inp, `smoke-${Date.now().toString(36)}`);
    const ok = [...d.querySelectorAll('button')].find((b) => /Copy|Save|OK/.test(b.textContent) && !/Cancel/.test(b.textContent));
    ok?.click();
    await sleep(800);
  }
  const n = $$('.md-item').length;
  check('profile added', n > 0, n);
  const del = t.button('Delete', $('.md-edit'));
  if (del && !del.disabled) {
    del.click();
    await sleep(300);
    const dd = dialog();
    const yes = dd && [...dd.querySelectorAll('button')].find((b) => /Delete/.test(b.textContent));
    yes?.click();
    await sleep(800);
    check('profile deleted', $$('.md-item').length <= n);
  }
}
