// theta app, the Postflop page: best response and WHY over the grid. (postflop.js puts the parts on the page.)
import { run } from '../api.js';
import { h, fmt, store } from '../ui.js';
import { bestResponseView, whyView, whyPanel } from '../exploit.js';
import { slowQuestions, isGivenUp } from '../slowquestions.js';

export function createBestResponse(onScreen, pageParts) {
  const viewCache = new Map();
  const slow = slowQuestions();
  let whyPin = null;
  let whyPreview = null;
  let whyTarget = null;

  function setView(v) {
    onScreen.view = v;
    store.set('postflop.view', v);
    whyPreview = null;
    pageParts.decision.draw();
  }
  function viewKey() { return `${onScreen.view}|${onScreen.handle}|${onScreen.path}|${onScreen.solveTick}|${onScreen.view === 'why' ? whyTarget ?? '' : ''}`; }
  function altView(deco) {
    if (onScreen.view === 'solved' || onScreen.node.type !== 'decision') return null;
    if (onScreen.view === 'ladder') return { panel: pageParts.ladder.ladderView(), replace: true };
    const key = viewKey();
    const r = viewCache.get(key);
    if (!r) {
      viewCache.set(key, { loading: true });
      const args = { handle: onScreen.handle, line: onScreen.path };
      if (onScreen.view === 'why' && whyTarget) args.target = whyTarget;
      const asked = onScreen.view === 'best' ? slow.before(() => run('postflop_exploit', args)) : slow.ask('postflop_why', key, args, () => viewKey() === key);
      asked.then((x) => viewCache.set(key, x), (e) => { if (isGivenUp(e)) viewCache.delete(key); else viewCache.set(key, { error: e.message }); }).then(() => { if (viewKey() === key && onScreen.node) pageParts.decision.draw(); });
    }
    if (!r || r.loading) return { panel: h('p', { class: 'small muted' }, onScreen.view === 'best' ? 'Working out the best response…' : 'Splitting each hand\'s gain over the opponent\'s range (a flop takes a while)…') };
    if (r.error) return { panel: h('p', { class: 'small err' }, r.error) };
    if (onScreen.view === 'best') {
      const bv = bestResponseView(r, onScreen.node, deco);
      pageParts.decision.rv.setTitle(`${pageParts.decision.nameOf(onScreen.node.player)} best response`);
      pageParts.decision.rv.set({ ...pageParts.values.withEq(bv), unit: pageParts.values.unitOf(), ...pageParts.values.eqrExtras() });
      const t = r.totals || {};
      return { panel: h('div', { class: 'sec' },
        h('div', { class: 'sec-t' }, h('span', null, 'Best response'), h('span', { class: 'faint' }, 'no re-solve')),
        h('p', { class: 'small muted' }, `Each hand's best reply from here on to ${pageParts.decision.nameOf(onScreen.node.player === 'OOP' ? 'ip' : 'oop')} as he plays now (his locks included), pure per combo. Cell weights are the solved reach.`),
        h('dl', { class: 'kv' },
          h('dt', null, 'Solved EV'), h('dd', null, `${fmt.num(t.ev, 2)} ${pageParts.values.unitOf()}`),
          h('dt', null, 'Best response EV'), h('dd', null, `${fmt.num(t.best_ev, 2)} ${pageParts.values.unitOf()}`),
          h('dt', null, 'Gain a hand'), h('dd', null, `${fmt.signed(t.gain, 3)} ${pageParts.values.unitOf()}`))) };
    }
    const filterKind = whyPreview ?? whyPin;
    pageParts.decision.rv.setTitle(`${pageParts.decision.nameOf(onScreen.node.player)}: why ${r.target?.label || 'bet'}${filterKind ? `, ${filterKind}` : ''}`);
    pageParts.decision.rv.set({ ...pageParts.values.withEq(whyView(r, filterKind)), unit: pageParts.values.unitOf(), ...pageParts.values.eqrExtras() });
    const targets = deco.filter((a) => a.kind === 'bet' || a.kind === 'raise' || a.kind === 'allin').map((a) => ({ index: a.index, label: a.label, token: a.token }));
    return { panel: whyPanel(r, {
      pinned: whyPin,
      targets,
      onTarget: (t) => { whyTarget = t.token; pageParts.decision.draw(); },
      onPreview: (k) => { whyPreview = k; const c = viewCache.get(viewKey()); if (c && !c.loading && !c.error) { pageParts.decision.rv.setTitle(`${pageParts.decision.nameOf(onScreen.node.player)}: why ${c.target?.label || 'bet'}${(k ?? whyPin) ? `, ${k ?? whyPin}` : ''}`); pageParts.decision.rv.set({ ...pageParts.values.withEq(whyView(c, whyPreview ?? whyPin)), unit: pageParts.values.unitOf(), ...pageParts.values.eqrExtras() }); } },
      onPin: (k) => { whyPin = k; whyPreview = null; pageParts.decision.draw(); },
    }) };
  }

  return {
    altView,
    setView,
    slow,
  };
}
