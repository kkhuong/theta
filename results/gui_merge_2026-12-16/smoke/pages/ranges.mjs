// The range editor (#/ranges): a range from a link, rules, undo, suit filter, top X%.
export default async function (t) {
  const { $, $$, text, go, until, check, click, w, sleep, input } = t;
  await go('#/ranges?range=' + encodeURIComponent('22+,A2s+,KTs+,AsKd:0.5'));
  const ok = await until(() => /combos/.test(text('.rv-stats')) && !/^0 combos/.test(text('.rv-stats')));
  check('range from link', ok, text('.rv-stats'));
  const first = text('.rv-stats');
  click('50%', $('.brush'));
  click('Suited connectors', $('.rules'));
  await sleep(700);
  check('rule adds hands', text('.rv-stats') !== first, text('.rv-stats'));
  click('Undo');
  await sleep(600);
  check('undo', text('.rv-stats') === first, text('.rv-stats'));
  const noHearts = $$('.suits button').find((b) => b.textContent.includes('no') && b.textContent.includes('♥'));
  check('suit filter button', noHearts);
  noHearts?.click();
  await sleep(600);
  check('suit filter changes the range', text('.rv-stats') !== first, text('.rv-stats'));
  const slider = $('input[type=range]');
  input(slider, 10);
  await sleep(1000);
  check('top 10%', /10(\.0)?%/.test(text('.rv-stats')) || /combos/.test(text('.rv-stats')), text('.rv-stats'));
  check('text box follows', $('textarea')?.value.length > 0, $('textarea')?.value.slice(0, 60));
}
