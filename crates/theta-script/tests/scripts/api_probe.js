// Not a tree script: a function that reads everything a decision context
// offers, with ordinary and with odd arguments, and returns it as JSON. The
// harness calls it at every decision of a tree ("probeEach"); HRC and the
// port must return the same text. An exception counts as "ERR" (the
// messages differ between the engines).
function (ctx) {
	const act = a => a == null ? null : [a.getPlayer(), a.getStreet(), a.getAmount(), [FOLD, CHECK, CALL, RAISE].indexOf(a.getActionType())];
	const acts = list => Array.from(list, act);
	const pot = ctx.getPotState();
	const n = ctx.getNumberOfPlayers();
	const seats = [...Array(n).keys()];
	const reads = [
		() => [ctx.getSizeBigBlind(), ctx.getSizeSmallBlind(), ctx.getSizeAnte()],
		() => [ctx.getStreet(), ctx.getFlatCallCount(), ctx.getBetCount(), n, ctx.getActivePlayer()],
		() => [ctx.getPlayerIndexSmallBlind(), ctx.getPlayerIndexBigBlind(), ctx.getPlayerIndexButton()],
		() => act(ctx.getLastRaiseAction()),
		() => [-2, -1, ...seats, n, 40].map(i => ctx.isPlayerInBlinds(i)),
		() => seats.map(a => seats.map(b => ctx.isPlayerInPosition(a, b))),
		() => [ctx.isPlayerInPosition(-1, 0), ctx.isPlayerInPosition(n, -3), ctx.isPlayerInPosition(2147483647, 1), ctx.isPlayerInPosition(-2147483648, 0)],
		() => [0, 0.004, 1, 2.25, 2.5, 3.14159, 40, 1e6, -3, 1e300, -1e300].map(x => ctx.sizingBigBlinds(x)),
		() => [ctx.sizingMinimum(), ctx.sizingAllIn()],
		() => [0, 0.1, 0.33, 0.5, 2 / 3, 0.75, 1, 1.5, 3, 100, -0.5, -2, 1e-9].map(x => ctx.sizingPot(x)),
		() => [1e17, 1e300, -1e300, Infinity, -Infinity, NaN].map(x => ctx.sizingPot(x)),
		() => [-5, 0, 1, 2, 3, 4, 7, 50, 100000, 2147483647].map(x => ctx.sizingGeometric(x)),
		() => [0.01, 0.1, 0.25, 0.33, 0.5, 0.66, 0.75, 1, 1.5, 2, 10, 1000].map(x => ctx.sizingGeometricHint(x)),
		() => [0, -0.1, -0.49, -0.5, -0.6, -1, -10, 1e300, Infinity, -Infinity, NaN].map(x => ctx.sizingGeometricHint(x)),
		() => ["2bb", "2.5bb, 3bb", "3x", "2.2x + 1x", "2.5bb + 1bb + 0.5bb", "50%", "100%, 33.3%", "all-in", "ai", "ALLIN, 4BB", "", "3", "2bb,,3bb", " 2bb ", "1.x", ".5bb", "2bb + 1x", "07%"].map(t => Array.from(ctx.sizingsPreflop(t))),
		() => ["2 bb", "2bbb", "bb", "x", "2e", "50g", "2bb + 50%", "-", "none", "1..2bb", "+", "2bb +", "+2bb", "%", "50%%", "2,5bb", "9999999999999999999999bb + 9999999999999999999999bb", "aix", "raise"].map(t => { try { return Array.from(ctx.sizingsPreflop(t)); } catch (e) { return "ERR"; } }),
		() => ["66%", "66", "33%, 75%", "66g", "50g, 125g", "1e", "2e", "3e", "2.5e", "2.5x", "3bb", "ai", "all-in, 50%", "", "-", "none", "100%,2e,ai", " 50% "].map(t => Array.from(ctx.sizingsPostflop(t))),
		() => ["0e", "0.4e", "0.5e", "0.6e", "1.5e", "e", "g", "2bb + 1bb", "50%+", "none ", "--", "NONE", "66G", "3E", "2X", "pot", "1e3", "1e1e", "bb", "3b", "-50%", "50%%"].map(t => { try { return Array.from(ctx.sizingsPostflop(t)); } catch (e) { return "ERR"; } }),
		() => [ctx.sizingsPostflop(null), ctx.sizingsPostflop(undefined)],
		() => ctx.getStackPotRatio(),
		() => [ctx.isDonkBet(), ctx.isClosingAction()],
		() => acts(ctx.getActionSequenceFull()),
		() => acts(ctx.getActionSequence()),
		() => [-3, -1, 0, 1, 2, 3, 4, 100].map(s => acts(ctx.getActionSequence(s))),
		() => [pot.getStreet(), pot.getChipsTotalPot(), pot.countPlayersFolded(), pot.countPlayersLive(), pot.countPlayersAllIn()],
		() => seats.map(i => [pot.getChipsActive(i), pot.getChipsRemaining(i), pot.getChipsDead(i), pot.hasPlayerFolded(i), pot.isPlayerAllIn(i)]),
		() => [-33, -32, -31, -1, n, 31, 32, 33, 64 + 1].map(i => pot.hasPlayerFolded(i)),
		// Conversions GraalJS refuses, and what the objects look like.
		...[
			() => ctx.getBetCount(1), () => ctx.sizingPot(), () => ctx.sizingPot(1, 2), () => ctx.sizingPot("1"), () => ctx.sizingPot(null),
			() => ctx.sizingPot(true), () => ctx.sizingPot([1]), () => ctx.sizingPot({}), () => ctx.sizingGeometric(2.5), () => ctx.sizingGeometric("2"),
			() => ctx.sizingGeometric(2147483648), () => ctx.sizingGeometric(NaN), () => ctx.sizingsPreflop(3), () => ctx.sizingsPreflop(null),
			() => ctx.sizingsPreflop(), () => ctx.sizingsPreflop(["2bb"]), () => ctx.sizingsPostflop(66), () => ctx.sizingsPostflop("a", "b"),
			() => ctx.isPlayerInBlinds(0.5), () => ctx.isPlayerInBlinds(), () => ctx.isPlayerInPosition(1), () => ctx.isPlayerInPosition(0, "1"),
			() => ctx.getActionSequence("0"), () => ctx.getActionSequence(null), () => ctx.getActionSequence(undefined), () => ctx.getActionSequence(0, 1),
			() => ctx.getActionSequence(0.5), () => pot.getChipsActive(-1), () => pot.getChipsActive(n), () => pot.getChipsRemaining(n),
			() => pot.getChipsDead(-1), () => pot.isPlayerAllIn(n), () => pot.isPlayerAllIn(-1), () => pot.getChipsActive(0.5), () => pot.getChipsActive(),
			() => pot.hasPlayerFolded("0"), () => pot.hasPlayerFolded(), () => pot.getStreet(0), () => ctx.noSuchMethod(), () => pot.noSuchMethod(),
			() => ctx.getLastRaiseAction().getAmount(1),
		].map(f => () => { f(); return "no error"; }),
		() => [typeof ctx, typeof pot, typeof ctx.getBetCount, typeof ctx.sizingAllIn(), typeof ctx.getStackPotRatio(), typeof ctx.isDonkBet(), typeof RAISE],
		() => [ctx.noSuchProperty === undefined, pot.noSuchProperty === undefined, Array.isArray(ctx.sizingsPreflop("2bb")), Array.isArray(ctx.getActionSequenceFull())],
		() => [FOLD == FOLD, FOLD == CHECK, CHECK == CALL, CALL == RAISE, RAISE === RAISE, FOLD === 0, RAISE == null, [PREFLOP, FLOP, TURN, RIVER]],
		() => [ctx.sizingPot(1.0) === ctx.sizingPot(1), ctx.sizingGeometric(2.0) === ctx.sizingGeometric(2), pot.getChipsActive(0.0) === pot.getChipsActive(0)],
		() => [ctx.getPotState() === ctx.getPotState(), ctx.getPotState().getChipsTotalPot() === pot.getChipsTotalPot()],
		() => [Math.pow(1.7, 0.31), Math.pow(ctx.getStackPotRatio() * 2 + 1, 1 / 3), Math.exp(ctx.getStackPotRatio() / 7), Math.log(pot.getChipsTotalPot())],
		() => [Math.pow(2, NaN), Math.pow(NaN, 0), Math.pow(1, Infinity), Math.pow(-1, -Infinity), Math.pow(0, -1), Math.pow(-8, 1 / 3), Math.log(-1), Math.log(0), Math.exp(1000)].map(String),
	];
	return JSON.stringify(reads.map(f => { try { const v = f(); return v === undefined ? "undefined" : v; } catch (e) { return "ERR"; } }));
}
