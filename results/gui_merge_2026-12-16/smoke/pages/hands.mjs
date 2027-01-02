// My hands (#/hands): paste histories, review, mistakes, replay, leaks, stats, trend.
import fs from 'node:fs';
export async function before(t) {
  await t.setPaused({ myHands: false });
  localStorage.setItem('theta.myhands.settings', JSON.stringify({ payouts: '', maxPush: 15, postflop: true, maxPost: 2 }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, key, sleep, w, input, ROOT } = t;
  const hh = fs.readFileSync(`${ROOT}/crates/theta-api/tests/data/my_hands.txt`, 'utf8');
  await go('#/hands');
  await sleep(300);
  input($('textarea'), hh);
  click('Review');
  check('review', await until(() => $$('.center .tbl tbody tr').length > 0 || text('.err'), 300000), text('.err'));
  $$('.center .tbl tbody tr')[0]?.click();
  await sleep(300);
  check('replay', $$('.mh-acts li').length > 0);
  key('ArrowRight', {}, document.body);
  await sleep(100);
  for (const tab of ['Leaks', 'You vs the solve', 'Trend']) {
    $$('.mh-head .seg button').find((b) => b.textContent === tab)?.click();
    await sleep(200);
    check(`tab ${tab}`, $('.center .tbl') || $('.mh-trend'));
  }
}
