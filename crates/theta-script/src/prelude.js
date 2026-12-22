// Evaluated once in a fresh context, before the user's script. Defines the
// globals HRC's bridge defines (`qq`) and returns the helpers the Rust side
// calls. `host` holds the native functions; nothing here is reachable from
// the script except the globals and the objects handed to it.
(function (host) {
	'use strict';
	const from = Array.from, isArray = Array.isArray, isView = ArrayBuffer.isView, freeze = Object.freeze;
	const create = Object.create, tag = Object.prototype.toString, Str = String;
	const data = new WeakMap();
	const define = (target, name, value) => Object.defineProperty(target, name, { value, enumerable: true });

	// HRC passes Java enum constants: opaque objects that only compare.
	const types = [freeze({}), freeze({}), freeze({}), freeze({})];
	const globals = { FOLD: types[0], CHECK: types[1], CALL: types[2], RAISE: types[3], PREFLOP: 0, FLOP: 1, TURN: 2, RIVER: 3 };
	for (const name in globals)
		globalThis[name] = globals[name];

	// Java's arithmetic for the functions a sizing formula is likely to use.
	const math = { pow: host.pow, exp: host.exp, log: host.log };
	for (const name in math)
		Object.defineProperty(Math, name, { value: math[name], writable: true, configurable: true });

	const text = (...args) => args.map(a => { try { return Str(a); } catch (e) { return '?'; } }).join(' ');
	const log = (...args) => host.log_line(text(...args));
	globalThis.print = log;
	globalThis.console = { log, info: log, warn: log, error: log, debug: log, trace: log };

	// A method that checks its argument count as GraalJS does for a Java method.
	const method = (proto, name, min, max, body) => define(proto, name, function (...args) {
		const own = data.get(this);
		if (own === undefined)
			throw new TypeError(name + ': called on a foreign object');
		if (args.length < min || args.length > max)
			throw new TypeError(name + ': Arity error - expected: ' + min + ' actual: ' + args.length);
		return body(own, args);
	});
	const wrap = (proto, own) => {
		const object = create(proto);
		data.set(object, own);
		return freeze(object);
	};

	// IPlayerAction: own = [player, street, amount, type]
	const actionProto = {};
	['getPlayer', 'getStreet', 'getAmount'].forEach((name, i) => method(actionProto, name, 0, 0, own => own[i]));
	method(actionProto, 'getActionType', 0, 0, own => types[own[3]]);
	freeze(actionProto);
	const action = own => own === null ? null : wrap(actionProto, own);
	const actions = flat => {
		const list = [];
		for (let i = 0; i < flat.length; i += 4)
			list.push(wrap(actionProto, [flat[i], flat[i + 1], flat[i + 2], flat[i + 3]]));
		return list;
	};

	// IDecisionContext and IPotState: own = the native function of one position.
	const ctxProto = {}, potProto = {};
	const plain = (proto, names, first, arity) =>
		names.forEach((name, i) => method(proto, name, arity, arity, (own, args) => own(first + i, args)));
	plain(ctxProto, ['getSizeBigBlind', 'getSizeSmallBlind', 'getSizeAnte', 'getStreet', 'getFlatCallCount', 'getBetCount',
		'getNumberOfPlayers', 'getActivePlayer', 'getPlayerIndexSmallBlind', 'getPlayerIndexBigBlind', 'getPlayerIndexButton',
		'sizingMinimum', 'sizingAllIn', 'getStackPotRatio', 'isDonkBet', 'isClosingAction'], 0, 0);
	plain(ctxProto, ['isPlayerInBlinds', 'sizingBigBlinds', 'sizingPot', 'sizingGeometric', 'sizingGeometricHint',
		'sizingsPreflop', 'sizingsPostflop'], 20, 1);
	method(ctxProto, 'isPlayerInPosition', 2, 2, (own, args) => own(30, args));
	method(ctxProto, 'getLastRaiseAction', 0, 0, (own, args) => action(own(31, args)));
	method(ctxProto, 'getActionSequenceFull', 0, 0, (own, args) => actions(own(32, args)));
	method(ctxProto, 'getActionSequence', 0, 1, (own, args) => actions(own(33, args)));
	method(ctxProto, 'getPotState', 0, 0, own => wrap(potProto, own));
	plain(potProto, ['getStreet', 'getChipsTotalPot', 'countPlayersFolded', 'countPlayersLive', 'countPlayersAllIn'], 40, 0);
	plain(potProto, ['getChipsActive', 'getChipsRemaining', 'getChipsDead', 'hasPlayerFolded', 'isPlayerAllIn'], 50, 1);
	freeze(ctxProto);
	freeze(potProto);

	// What Value.asLong / asBoolean accept besides primitives: boxed ones.
	const unbox = v => (v instanceof Number || v instanceof Boolean || v instanceof BigInt) ? v.valueOf() : v;
	// What Value.hasArrayElements accepts.
	const listLike = v => isArray(v) || (isView(v) && !(v instanceof DataView)) || tag.call(v) === '[object Arguments]';

	// HRC looks the functions up by name at every call, in the global scope
	// including top-level `let` and `const`.
	const lookup = {
		getSizingsPreflop: () => typeof getSizingsPreflop === 'undefined' ? undefined : getSizingsPreflop,
		canFlatCallPreflop: () => typeof canFlatCallPreflop === 'undefined' ? undefined : canFlatCallPreflop,
		getSizingsPostflop: () => typeof getSizingsPostflop === 'undefined' ? undefined : getSizingsPostflop,
		canFlatCallPostflop: () => typeof canFlatCallPostflop === 'undefined' ? undefined : canFlatCallPostflop,
		hasNextStreetBetting: () => typeof hasNextStreetBetting === 'undefined' ? undefined : hasNextStreetBetting,
	};

	return {
		context: own => wrap(ctxProto, own),
		lookup: name => lookup[name](),
		sizes: v => listLike(v) ? from(v, unbox) : [unbox(v)],
		unbox,
		describe: e => {
			try {
				let message = Str(e);
				// Where in the user's script: the innermost frame that is in it.
				const frames = e instanceof Error && typeof e.stack === 'string' ? e.stack.split('\n') : [];
				const frame = frames.find(line => line.includes('script.js:'));
				if (frame !== undefined)
					message += ' (' + frame.trim() + ')';
				return message;
			} catch (other) {
				return 'exception';
			}
		},
	};
})
