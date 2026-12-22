/*
 * Test script: rules from the action history, written in current JavaScript
 * (classes, destructuring, generators, Map, template literals, optional
 * chaining, top-level const and arrow functions instead of declarations).
 * Uses getActionSequenceFull, getActionSequence() and (street), every
 * IPlayerAction method and the four action constants.
 */

const KINDS = new Map([[FOLD, "f"], [CHECK, "x"], [CALL, "c"], [RAISE, "r"]]);
var AGGRESSION_CAP = 2;
var POSTFLOP_STREETS = [FLOP, TURN];

class History {
	constructor(ctx) {
		this.ctx = ctx;
		this.all = Array.from(ctx.getActionSequenceFull());
		this.street = Array.from(ctx.getActionSequence());
	}

	// "rc/xr": one letter per action, streets separated.
	get text() {
		let parts = [];
		for (let street = PREFLOP; street <= this.ctx.getStreet(); street++)
			parts.push(Array.from(this.ctx.getActionSequence(street), a => KINDS.get(a.getActionType())).join(""));
		return parts.join("/");
	}

	*by(player) {
		for (const action of this.all)
			if (action.getPlayer() === player)
				yield action;
	}

	raisesBy(player) {
		return [...this.by(player)].filter(a => a.getActionType() === RAISE).length;
	}

	check() {
		// The per-street lists must add up to the full list, in order.
		let joined = [];
		for (let street = PREFLOP; street <= RIVER; street++)
			joined.push(...this.ctx.getActionSequence(street));
		const same = (a, b) => a.getPlayer() == b.getPlayer() && a.getStreet() == b.getStreet()
			&& a.getAmount() == b.getAmount() && a.getActionType() == b.getActionType();
		if (joined.length != this.all.length || !joined.every((a, i) => same(a, this.all[i])))
			throw new Error(`history mismatch at ${this.text}`);
		if (this.street.some(a => a.getStreet() != this.ctx.getStreet()))
			throw new Error("street list holds another street");
		if (this.ctx.getActionSequence(-1).length != this.street.length || this.ctx.getActionSequence(9).length != 0)
			throw new Error("street arguments");
		for (const a of this.all) {
			const kind = a.getActionType();
			if ((kind === FOLD || kind === CHECK) && a.getAmount() != 0)
				throw new Error("fold or check with an amount");
			if (!KINDS.has(kind))
				throw new Error("unknown action type");
		}
		const last = this.ctx.getLastRaiseAction();
		const raises = this.all.filter(a => a.getActionType() == RAISE);
		if ((last?.getAmount() ?? -1) != (raises.at(-1)?.getAmount() ?? -1))
			throw new Error("last raise");
	}
}

const getSizingsPreflop = ctx => {
	const h = new History(ctx);
	h.check();
	const me = ctx.getActivePlayer();
	// A player who already raised may only move in; limpers get a bigger open.
	if (h.raisesBy(me) > 0 || ctx.getBetCount() > AGGRESSION_CAP)
		return [ctx.sizingAllIn()];
	const limps = h.street.filter(a => a.getActionType() == CALL).length;
	const [first, second = "all-in"] = ctx.getBetCount() == 1 ? [`${2.5 + limps}bb`] : ["3x", "55%"];
	return [first, second].flatMap(text => Array.from(ctx.sizingsPreflop(text)));
};

let canFlatCallPreflop = ctx => {
	const h = new History(ctx);
	// No overcalls, and no calling after having limped and been raised twice.
	const { length: calls } = h.street.filter(a => a.getActionType() === CALL && a.getAmount() > 0);
	return ctx.getFlatCallCount() == 0 && !(h.text.match(/r/g)?.length >= 2 && calls > 0);
};

const getSizingsPostflop = ctx => {
	const h = new History(ctx);
	h.check();
	const me = ctx.getActivePlayer();
	const pattern = h.text.split("/").pop();
	// Check-raise allowed once; the preflop raiser bets small, others big.
	if (pattern.includes("r") && (pattern.match(/r/g).length > 1 || !pattern.startsWith("x")))
		return [];
	const aggressor = ctx.getLastRaiseAction()?.getPlayer() === me;
	const previous = Array.from(ctx.getActionSequence(ctx.getStreet() - 1));
	const checkedThrough = ctx.getStreet() > FLOP && previous.every(a => a.getActionType() === CHECK || a.getActionType() === FOLD);
	const fractions = aggressor ? [0.33] : checkedThrough ? [0.5, 1] : [0.75];
	return fractions.map(f => ctx.sizingPot(f));
};

const hasNextStreetBetting = ctx => POSTFLOP_STREETS.includes(ctx.getStreet() + 1) && ctx.getPotState().countPlayersLive() >= 2;
