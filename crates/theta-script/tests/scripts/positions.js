/*
 * Test script: sizes by seat and blind structure.
 * Uses the seat queries, the blind sizes, sizingBigBlinds / sizingMinimum /
 * sizingAllIn, getLastRaiseAction, getActionSequence(street), the street
 * constants, a single number instead of an array, empty arrays, sizes outside
 * the legal range and canFlatCallPostflop.
 */

var MAX_RAISES = 3;
var LAST_STREET = FLOP;

function seatName(ctx, seat) {
	if (seat == ctx.getPlayerIndexBigBlind())
		return "BB";
	if (seat == ctx.getPlayerIndexSmallBlind())
		return "SB";
	if (seat == ctx.getPlayerIndexButton())
		return "BU";
	return "EP";
}

function getSizingsPreflop(ctx) {
	let me = ctx.getActivePlayer();
	let bb = ctx.getSizeBigBlind();
	let bets = ctx.getBetCount();
	if (bets >= MAX_RAISES)
		return ctx.sizingAllIn(); // one number, not an array

	if (bets == 1) {
		// Opens: bigger from the blinds, with a bit more when there are antes.
		let size = ctx.isPlayerInBlinds(me) ? 3 : seatName(ctx, me) == "BU" ? 2 : 2.5;
		if (ctx.getSizeAnte() > 0)
			size += 0.25;
		if (ctx.getSizeSmallBlind() * 2 > bb)
			size += 0.5;
		// Deliberately also offers sizes below the minimum and above all-in.
		return [ctx.sizingBigBlinds(size), 1, bb * 100000, ctx.sizingMinimum()];
	}

	let raise = ctx.getLastRaiseAction();
	let factor = ctx.isPlayerInPosition(me, raise.getPlayer()) ? 3 : 4;
	if (raise.getStreet() != PREFLOP)
		throw new Error("a preflop raise on another street");
	// Not rounded through the context: the builder clamps it.
	return [raise.getAmount() * factor];
}

function canFlatCallPreflop(ctx) {
	let me = ctx.getActivePlayer();
	if (ctx.getBetCount() == 1)
		return seatName(ctx, me) == "SB"; // only the small blind limps
	// Call a raise in position or from the big blind, once per raise.
	let raiser = ctx.getLastRaiseAction().getPlayer();
	return ctx.getFlatCallCount() == 0 && (ctx.isPlayerInPosition(me, raiser) || me == ctx.getNumberOfPlayers() - 1);
}

function getSizingsPostflop(ctx) {
	if (ctx.getBetCount() > 0)
		return []; // no raises after the flop
	// Bet one big blind per player who put chips in before the flop, at least two.
	let callers = new Set();
	for (let action of ctx.getActionSequence(PREFLOP))
		if (action.getAmount() > 0)
			callers.add(action.getPlayer());
	return ctx.sizingBigBlinds(Math.max(2, callers.size));
}

function canFlatCallPostflop(ctx) {
	// With three or more in the pot only the last player may call without raising.
	return ctx.getPotState().countPlayersLive() < 3 || ctx.isClosingAction();
}

function hasNextStreetBetting(ctx) {
	return ctx.getStreet() < LAST_STREET && ctx.getPotState().countPlayersLive() == 2;
}
