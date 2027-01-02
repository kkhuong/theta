// theta app, the Postflop page: EV, equity and EQR of the two players, in the unit on screen. (postflop.js puts the parts on the page.)
import { CLASS_NAMES } from '../range.js';
import { h, fmt, kv } from '../ui.js';
import { amountUnit } from '../simsmodel.js';

export function createValues(onScreen, pageParts) {
  const unitOf = () => (onScreen.node.ev_units === 'payout' ? '$' : amountUnit());

  /** The EV units of a payout-model (ICM) node, GTO Wizard's, for the range viewer's unit select: chip EV in bb
   *  (the default), CSTE, CSTE % of pot, $EV and TEQ, then the engine's own $ equity. The API gives the numbers
   *  (postflop_node's icm_units: each player's value of folding now and what one payout unit is in each unit,
   *  theta-payout evunits), so every unit here is (EV − fold value) × that. None under chip EV. */
  function evUnitsOf() {
    if (onScreen.node?.ev_units !== 'payout' || onScreen.node.type !== 'decision') return undefined;
    const units = [];
    if (Object.values(onScreen.node.grid || {}).some((g) => g?.chip_ev != null)) {
      units.push({ id: 'bb', label: amountUnit(), symbol: amountUnit(), title: 'Chip EV: the same strategies valued in chips', value: (c) => c.chip ?? null });
    }
    const iu = onScreen.node.icm_units;
    const fold = iu?.fold_value?.[onScreen.node.player === 'OOP' ? 'oop' : 'ip'];
    const per = iu?.per_payout;
    if (Number.isFinite(fold) && per) {
      const unit = (id, label, symbol, k, pct, title) => {
        if (!Number.isFinite(k)) return;
        const f = k * (pct ? 100 : 1);
        const map = (x) => (x - fold) * f;
        units.push({ id, label, symbol, title, value: (c) => (c.ev != null && Number.isFinite(c.ev) ? map(c.ev) : null), map });
      };
      const chips = `${fmt.num(iu.chips_in_play, 1)} ${amountUnit()} in play`;
      unit('cste', 'CSTE', 'bb CSTE', per.cste, false, `Chip-scaled tournament equity: $EV × chips in play ÷ prizes left, in bb (${chips}, ${fmt.num(iu.prizes_left, 0)} left); folding = 0`);
      unit('pot', 'CSTE % of pot', '% of pot', per.cste_pot, true, `CSTE ÷ the pot (${fmt.bb(iu.pot)} ${amountUnit()}): the share of the pot's value the hand captures`);
      unit('usd', '$EV', '$', per.usd, false, 'Prize money won or lost under ICM against folding now');
      unit('teq', 'TEQ', '% TEQ', per.teq, true, `Table equity: $EV ÷ the table's $EV (OOP's + IP's here, ${fmt.num(iu.table_ev, 0)})`);
    }
    if (units.length) units.push({ id: 'equity', label: '$ equity', symbol: '$', native: true, title: 'The hand\'s whole prize equity, not against folding' });
    return units;
  }

  const EQR_HELP = 'EQ: equity against the other range here (its share of the pot if the board is run out with no more betting). EV: the hand\'s EV from here (theta counts chips already put in since the start of the spot as spent). EQR = EV as a share of the pot / (EQ x P), P the pot as GTO Wizard counts it: the pot when the street began plus the player\'s chips on this street plus his chips on it when he last decided (facing a bet: his chips twice, so the bet still to call is left out); with no bet outstanding P is the whole pot. 100% realises exactly its equity, more overrealises, less underrealises.';
  /** Whether this node has EQR at all (a decision with some EQR); else every EQR column, value and
   *  line is left out (e.g. ICM without a chip EV), not shown as "–". */
  function nodeHasEqr() {
    if (onScreen.node?.type !== 'decision') return false;
    if (['oop', 'ip'].some((p) => onScreen.node.players?.[p]?.values?.eqr != null)) return true;
    if (Object.values(onScreen.node.grid || {}).some((g) => g?.eqr != null)) return true;
    return (onScreen.node.hands || []).some((x) => x.eqr != null);
  }
  /** The other player's numbers for a class, and the EQR note, for the hand panel. */
  function eqrExtras() {
    if (onScreen.node?.type !== 'decision') return {};
    const opp = onScreen.node.player === 'OOP' ? 'ip' : 'oop';
    const unit = unitOf();
    return {
      eqrNote: nodeHasEqr() ? onScreen.node.eqr_note || '' : '',
      detailExtra: (k) => {
        const v = onScreen.node.players?.[opp]?.class_values?.[CLASS_NAMES[k]];
        if (!v) return h('div', { class: 'hd-eq opp small' }, `${pageParts.decision.nameOf(opp)}: not in range`);
        return h('div', { class: 'hd-eq opp small', title: `${pageParts.decision.nameOf(opp)} with ${CLASS_NAMES[k]} at this node (not to act). ${EQR_HELP}` },
          kv(...[h('b', null, `${pageParts.decision.nameOf(opp)} ${CLASS_NAMES[k]}`),
            h('span', { class: 'num' }, `EV ${fmt.signed(v.ev, 2)} ${unit}`),
            v.chip_ev !== undefined ? h('span', { class: 'num' }, `chip EV ${fmt.signed(v.chip_ev, 2)} ${amountUnit()}`) : null,
            h('span', { class: 'num' }, `EQ ${fmt.pct1(v.eq)}`),
            nodeHasEqr() ? h('span', { class: 'num' }, `EQR ${v.eqr != null ? fmt.pct(v.eqr) : '–'}`) : null].filter(Boolean)));
      },
    };
  }
  /** A grid view of other numbers (best response, WHY) keeps each class's EQ / EQR from the node. */
  function withEq(view) {
    const cells = (view.cells || []).map((c, k) => {
      const g = onScreen.node.grid?.[CLASS_NAMES[k]];
      return c && g ? { ...c, eq: g.equity, eqr: g.eqr, chip: g.chip_ev } : c;
    });
    return { ...view, cells };
  }

  return {
    EQR_HELP,
    eqrExtras,
    evUnitsOf,
    nodeHasEqr,
    unitOf,
    withEq,
  };
}
