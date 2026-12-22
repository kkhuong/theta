/*
 * Test script: sizes from the chips in the pot.
 * Uses every IPotState method, getStackPotRatio, sizingPot, sizingGeometric,
 * sizingGeometricHint, sizingsPreflop / sizingsPostflop, isDonkBet,
 * isClosingAction, its own arithmetic with Math.pow / Math.exp / Math.log,
 * and asks the context when nobody is to act (hasNextStreetBetting).
 */

var GEO_STREETS = 2;
var POT_FRACTIONS = [0.5, 1.1];
var NOTATION_PRE = "2.5x + 1x, 80%";
var NOTATION_POST = "40%, 2e, 75g, 2.2x, 4bb";
var DONK = true;
var STREETS = 2;

// The pot and the effective stack, computed from the pot state alone.
function potAndStack(ctx) {
	let state = ctx.getPotState();
	let me = ctx.getActivePlayer();
	let n = ctx.getNumberOfPlayers();
	let pot = 0, top = 0, deepest = 0;
	for (let i = 0; i < n; i++) {
		pot += state.getChipsActive(i) + state.getChipsDead(i);
		top = Math.max(top, state.getChipsActive(i));
		if (i != me && !state.hasPlayerFolded(i))
			deepest = Math.max(deepest, state.getChipsActive(i) + state.getChipsRemaining(i));
	}
	let call = top - state.getChipsActive(me);
	let behind = Math.min(state.getChipsRemaining(me) - call, deepest - top);
	// The big blind's ante for the table is in the total but in nobody's chips.
	let dead = state.getChipsTotalPot() - pot;
	return { pot: pot + dead + call, behind: behind, called: state.getChipsActive(me) + call };
}

// The geometric bet for a number of streets, in the script's own arithmetic.
function ownGeometric(ctx, streets) {
	let p = potAndStack(ctx);
	let growth = Math.pow((p.pot + 2 * p.behind) / p.pot, 1 / streets);
	let viaLog = Math.exp(Math.log((p.pot + 2 * p.behind) / p.pot) / streets);
	if (Math.abs(growth - viaLog) > 1e-9)
		throw new Error("pow and exp/log disagree");
	return p.called + Math.ceil(p.pot * (growth - 1) / 2);
}

function getSizingsPreflop(ctx) {
	let state = ctx.getPotState();
	if (state.getStreet() != PREFLOP || state.getStreet() != ctx.getStreet())
		throw new Error("street mismatch");
	if (ctx.getBetCount() >= 3 || state.countPlayersAllIn() > 0)
		return [ctx.sizingAllIn()];
	let sizes = Array.from(ctx.sizingsPreflop(NOTATION_PRE));
	if (ctx.getStackPotRatio() < 4)
		sizes.push(ctx.sizingGeometric(1));
	else
		sizes.push(ownGeometric(ctx, 3));
	return sizes;
}

function canFlatCallPreflop(ctx) {
	let state = ctx.getPotState();
	// Nobody may be all-in, and at most one fold fewer than players.
	return state.countPlayersAllIn() == 0 && (ctx.isClosingAction() || state.countPlayersFolded() >= ctx.getNumberOfPlayers() - 2);
}

function getSizingsPostflop(ctx) {
	if (ctx.isDonkBet() && !DONK)
		return [];
	if (ctx.getBetCount() >= 2)
		return ctx.sizingAllIn();
	let sizes = [];
	if (ctx.getBetCount() == 0) {
		sizes.push(...POT_FRACTIONS.map(f => ctx.sizingPot(f)));
		sizes.push(ctx.sizingGeometric(GEO_STREETS), ctx.sizingGeometricHint(0.6));
		sizes.push(ownGeometric(ctx, GEO_STREETS));
	} else {
		let fromNotation = ctx.sizingsPostflop(NOTATION_POST);
		sizes.push(...fromNotation);
		if (ctx.sizingsPostflop(null) !== null || ctx.sizingsPostflop("-").length != 0)
			throw new Error("null and empty notation");
	}
	if (ctx.getStackPotRatio() <= 1.5)
		sizes.push(ctx.sizingAllIn());
	return sizes;
}

function hasNextStreetBetting(ctx) {
	// Nobody is to act here: these still answer.
	if (ctx.getActivePlayer() != -1 || ctx.sizingAllIn() != -1 || ctx.sizingMinimum() != -1)
		throw new Error("a player to act at the end of a street");
	let state = ctx.getPotState();
	let live = state.countPlayersLive();
	if (live + state.countPlayersAllIn() + state.countPlayersFolded() != ctx.getNumberOfPlayers())
		throw new Error("player counts");
	// Stop when the pot is already larger than the smallest live stack.
	let smallest = Infinity;
	for (let i = 0; i < ctx.getNumberOfPlayers(); i++)
		if (!state.hasPlayerFolded(i) && !state.isPlayerAllIn(i))
			smallest = Math.min(smallest, state.getChipsRemaining(i));
	return live >= 2 && ctx.getStreet() < STREETS && state.getChipsTotalPot() < 3 * smallest;
}
