//! HRC's free-form tree-building scripts. HRC compatibility (layer 2 of docs/ARCHITECTURE.md, its own crate beside
//! theta-hrc): it depends only on theta-preflop, and theta-api runs it.
//!
//! In HRC a tree is built from rules written in JavaScript: its own four
//! scripts behind the tree-configuration page, or a script the user loads.
//! A script defines
//!
//! ```js
//! function getSizingsPreflop(ctx)    // raise sizes before the flop: array of amounts, or one amount
//! function canFlatCallPreflop(ctx)   // may the player call without closing the action?
//! function getSizingsPostflop(ctx)   // bet and raise sizes after the flop
//! function hasNextStreetBetting(ctx) // asked when a street ends: is there betting on the next?
//! function canFlatCallPostflop(ctx)  // optional; default true
//! ```
//!
//! and asks `ctx` about the position (HRC's `IDecisionContext`, `IPotState`,
//! `IPlayerAction`; the README lists the methods). Amounts are integers in
//! hundredths of a chip. This crate runs such a script and hands the result
//! to the tree builder of `theta-preflop` as [`theta_preflop::tree::custom::CustomRules`].
//!
//! Ported from HRC's `ScriptSizing` (`qq`), `ScriptDecisionContext` (`qp`),
//! `ScriptPotState` (`qt`) and `ScriptPlayerAction` (`qr`). The conversions
//! follow what HRC's engine (GraalJS with explicit host access) does, checked
//! against it: methods demand their exact number of arguments, an integer
//! parameter refuses 1.5 and "1", a result must be a number without a
//! fraction (or a list of them) or a real boolean.
//!
//! # Engine and sandbox
//!
//! The engine is QuickJS (through `rquickjs`): ES2023, small, compiled from C
//! with the crate. A script gets the language's own library and the globals
//! listed above, nothing else: no file, network, process, module or timer
//! access exists in the context (QuickJS's `std` and `os` modules are not
//! compiled in, and there is no module loader, so `import` fails). `print`
//! and `console.log` write a line to standard error. Each call into the
//! script may run for [`CALL_TIME_LIMIT`]; the context may use
//! [`MEMORY_LIMIT`] of memory.
//!
//! # Differences from HRC
//!
//! - HRC hands lists to the script as Java arrays (fixed length, `push`
//!   fails); here they are ordinary arrays.
//! - `Math.pow`, `Math.exp` and `Math.log` give Java's results bit for bit;
//!   the `**` operator and the other `Math` functions use the platform's
//!   library and can differ from HRC's in the last bit.
//! - HRC's `load` and `Graal` globals do not exist.
//! - The context objects are frozen. Assigning to one is ignored, as in
//!   HRC, but throws in a script that runs in strict mode.
//! - HRC evaluates the script once per builder thread; here there is one
//!   context. Scripts should not keep state between calls in either.

use theta_runtime::error::{Context as _, Error};
use theta_runtime::err;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use rquickjs::context::EvalOptions;
use rquickjs::{
    Array, Context, Ctx, Exception, Function, IntoJs, Object, Persistent, Runtime, Value,
};
use theta_preflop::betting::{ActionKind, HandSetup, Position};
use theta_preflop::grain::Grain;
use theta_preflop::jmath;
use theta_preflop::tree::custom::{self, Custom, CustomRules};
use theta_preflop::tree::{PostflopRules, TreeRules};

/// How long one call into a script may take.
pub const CALL_TIME_LIMIT: Duration = Duration::from_secs(10);
/// How much memory a script's context may allocate.
pub const MEMORY_LIMIT: usize = 256 << 20;

const PRELUDE: &str = include_str!("prelude.js");

mod snapshot;
use snapshot::Snapshot;

/// Appends settings to a script: one `NAME = <json>;` line each, after the
/// script text, so they overwrite its defaults. HRC builds the same lines
/// (`ScriptSources`) and evaluates them after the script; that only differs
/// from appending for a script in strict mode, where a line that sets an
/// undeclared name fails here.
pub fn with_settings<'a>(
    source: &str,
    settings: impl IntoIterator<Item = (&'a str, String)>,
) -> String {
    let mut text = format!("{source}\n");
    for (name, json) in settings {
        text.push_str(&format!("{name} = {json};\n"));
    }
    text
}

/// What a script may use; [`Limits::default`] is the two constants above.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub call_time: Duration,
    pub memory: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            call_time: CALL_TIME_LIMIT,
            memory: MEMORY_LIMIT,
        }
    }
}

/// One evaluated script.
pub struct Script {
    limits: Limits,
    // Field order is drop order: handles into the context go first.
    helpers: Persistent<Object<'static>>,
    context: Context,
    runtime: Runtime,
    /// When the running call must be over.
    deadline: Rc<Cell<Option<Instant>>>,
    /// The setup of the hand being built, shared by the snapshots.
    setup: RefCell<Option<Rc<HandSetup>>>,
}

#[track_caller]
fn js_error(e: rquickjs::Error) -> Error {
    Error::from_cause(e).context("script engine")
}

impl Script {
    /// Evaluates a script. Fails on a syntax error or if its top level throws.
    pub fn load(source: &str) -> Result<Self, Error> {
        Self::load_with(source, Limits::default())
    }

    /// As [`Self::load`], with other limits.
    pub fn load_with(source: &str, limits: Limits) -> Result<Self, Error> {
        let runtime = Runtime::new().map_err(js_error)?;
        runtime.set_memory_limit(limits.memory);
        let deadline: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
        let watched = Rc::clone(&deadline);
        runtime.set_interrupt_handler(Some(Box::new(move || {
            watched.get().is_some_and(|end| Instant::now() > end)
        })));
        let context = Context::full(&runtime).map_err(js_error)?;
        let helpers = context.with(|ctx| -> Result<_, Error> {
            let host = Object::new(ctx.clone()).map_err(js_error)?;
            host.set(
                "pow",
                Function::new(ctx.clone(), java_pow).map_err(js_error)?,
            )
            .map_err(js_error)?;
            host.set(
                "exp",
                Function::new(ctx.clone(), |x: f64| jmath::exp(x)).map_err(js_error)?,
            )
            .map_err(js_error)?;
            host.set(
                "log",
                Function::new(ctx.clone(), |x: f64| jmath::ln(x)).map_err(js_error)?,
            )
            .map_err(js_error)?;
            let log_line =
                Function::new(ctx.clone(), |line: String| eprintln!("{line}")).map_err(js_error)?;
            host.set("log_line", log_line).map_err(js_error)?;
            let prelude: Function = ctx.eval(PRELUDE).map_err(js_error)?;
            let helpers: Object = prelude.call((host,)).map_err(js_error)?;
            Ok(Persistent::save(&ctx, helpers))
        })?;
        let script = Script {
            limits,
            helpers,
            context,
            runtime,
            deadline,
            setup: RefCell::new(None),
        };
        script.guarded("the script", |ctx, helpers| {
            let mut options = EvalOptions::default();
            options.global = true;
            options.strict = false;
            options.filename = Some("script.js".into());
            match ctx.eval_with_options::<Value, _>(source, options) {
                Ok(_) => Ok(()),
                Err(e) => Err(describe(ctx, helpers, e)),
            }
        })?;
        Ok(script)
    }

    /// Runs `body` inside the context with the time limit armed, and puts
    /// `what` in front of an error.
    fn guarded<T>(
        &self,
        what: &str,
        body: impl for<'js> FnOnce(&Ctx<'js>, &Object<'js>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let end = Instant::now() + self.limits.call_time;
        self.deadline.set(Some(end));
        let result = self.context.with(|ctx| {
            let helpers = self.helpers.clone().restore(&ctx).map_err(js_error)?;
            body(&ctx, &helpers)
        });
        self.deadline.set(None);
        result.map_err(|e| {
            if Instant::now() > end {
                err!(
                    "{what}: stopped after {} seconds",
                    self.limits.call_time.as_secs_f64()
                )
            } else {
                e.context(what)
            }
        })
    }

    /// Calls the script function `name` with a context for `pos`. `None` if
    /// the function is missing and `optional`.
    fn call<T>(
        &self,
        name: &str,
        pos: &Position,
        optional: bool,
        convert: impl for<'js> FnOnce(&Object<'js>, Value<'js>) -> Result<T, Error>,
    ) -> Result<Option<T>, Error> {
        let setup = {
            let mut slot = self.setup.borrow_mut();
            match &*slot {
                Some(known) if **known == *pos.setup => Rc::clone(known),
                _ => Rc::clone(slot.insert(Rc::new(pos.setup.clone()))),
            }
        };
        let snapshot = Rc::new(Snapshot::new(&setup, pos));
        self.guarded(name, |ctx, helpers| {
            let lookup: Function = helpers.get("lookup").map_err(js_error)?;
            let function: Value = lookup
                .call((name,))
                .map_err(|e| describe(ctx, helpers, e))?;
            if function.is_undefined() || function.is_null() {
                return if optional {
                    Ok(None)
                } else {
                    Err("the script does not define this function".into())
                };
            }
            let Some(function) = function.as_function() else {
                return Err(err!(
                    "the script defines this name as a {}, not a function",
                    function.type_name()
                ));
            };
            let native = host_function(ctx, snapshot).map_err(js_error)?;
            let make: Function = helpers.get("context").map_err(js_error)?;
            let context: Value = make.call((native,)).map_err(js_error)?;
            let result: Value = function
                .call((context,))
                .map_err(|e| describe(ctx, helpers, e))?;
            convert(helpers, result).map(Some)
        })
    }

    fn sizes(&self, name: &str, pos: &Position) -> Result<Vec<i64>, Error> {
        let sizes = self.call(name, pos, false, |helpers, value| {
            let normalise: Function = helpers.get("sizes").map_err(js_error)?;
            let list: Array = normalise.call((value,)).map_err(Error::from_cause).context("cannot read the result")?;
            list.iter::<Value>().map(|item| units_of(&item.map_err(js_error)?, pos.setup.grain)).collect::<Result<Vec<i64>, Error>>()
        })?;
        Ok(sizes.unwrap_or_default())
    }

    fn flag(&self, name: &str, pos: &Position, default: Option<bool>) -> Result<bool, Error> {
        let flag = self.call(name, pos, default.is_some(), |helpers, value| {
            let unbox: Function = helpers.get("unbox").map_err(js_error)?;
            let value: Value = unbox.call((value,)).map_err(js_error)?;
            value
                .as_bool()
                .ok_or_else(|| err!("must return true or false, not {}", show(&value)))
        })?;
        Ok(flag.or(default).expect("a required function returned"))
    }

    /// `getSizingsPreflop(ctx)`: the raise sizes, as returned (not yet clamped or sorted).
    pub fn sizings_preflop(&self, pos: &Position) -> Result<Vec<i64>, Error> {
        self.sizes("getSizingsPreflop", pos)
    }

    /// `canFlatCallPreflop(ctx)`.
    pub fn can_flat_preflop(&self, pos: &Position) -> Result<bool, Error> {
        self.flag("canFlatCallPreflop", pos, None)
    }

    /// `getSizingsPostflop(ctx)`.
    pub fn sizings_postflop(&self, pos: &Position) -> Result<Vec<i64>, Error> {
        self.sizes("getSizingsPostflop", pos)
    }

    /// `canFlatCallPostflop(ctx)`; true if the script does not define it.
    pub fn can_flat_postflop(&self, pos: &Position) -> Result<bool, Error> {
        self.flag("canFlatCallPostflop", pos, Some(true))
    }

    /// `hasNextStreetBetting(ctx)`.
    pub fn has_next_street(&self, pos: &Position) -> Result<bool, Error> {
        self.flag("hasNextStreetBetting", pos, None)
    }

    /// Evaluates `function` (the source of a function of one argument) in
    /// the script's context, calls it with the decision context of `pos`
    /// and returns the result as text (`String(result)`). For inspecting
    /// what a script sees, and for the tests of the context API.
    pub fn eval_with_context(&self, pos: &Position, function: &str) -> Result<String, Error> {
        let setup = Rc::new(pos.setup.clone());
        let snapshot = Rc::new(Snapshot::new(&setup, pos));
        self.guarded("eval", |ctx, helpers| {
            let native = host_function(ctx, snapshot).map_err(js_error)?;
            let make: Function = helpers.get("context").map_err(js_error)?;
            let context: Value = make.call((native,)).map_err(js_error)?;
            let mut options = EvalOptions::default();
            options.strict = false;
            let function: Function = ctx
                .eval_with_options(format!("({function})"), options)
                .map_err(|e| describe(ctx, helpers, e))?;
            let result: Value = function
                .call((context,))
                .map_err(|e| describe(ctx, helpers, e))?;
            let text: Function = ctx.eval("String").map_err(js_error)?;
            text.call::<_, String>((result,))
                .map_err(|e| describe(ctx, helpers, e))
        })
    }

    /// Bytes the script's context has allocated.
    pub fn memory_used(&self) -> i64 {
        self.runtime.memory_usage().memory_used_size
    }
}

/// The message of a JavaScript exception.
fn describe<'js>(ctx: &Ctx<'js>, helpers: &Object<'js>, error: rquickjs::Error) -> Error {
    if !matches!(error, rquickjs::Error::Exception) {
        return Error::from_cause(error);
    }
    let thrown = ctx.catch();
    let text = helpers
        .get::<_, Function>("describe")
        .and_then(|f| f.call::<_, String>((thrown,)))
        .unwrap_or_else(|_| "exception".into());
    // A failed conversion inside `describe` leaves its own exception behind.
    let _ = ctx.catch();
    Error::new(text)
}

fn show(value: &Value) -> String {
    if let Some(n) = value.as_number() {
        return format!("{n}");
    }
    if let Some(s) = value.as_string() {
        return format!("the string \"{}\"", s.to_string().unwrap_or_default());
    }
    if value.is_array() {
        return "a list".into();
    }
    value.type_name().to_string()
}

/// A size a script returned, in the hand's units: a whole number of hundredths, as HRC has it; in a hand counted finer, the
/// nearest unit to any number of them.
fn units_of(value: &Value, grain: Grain) -> Result<i64, Error> {
    if grain == Grain::ONE {
        return to_long(value);
    }
    match value.as_number() {
        Some(x) if x.is_finite() && x.abs() < 1e15 => Ok((x * grain.times() as f64).round() as i64),
        _ => Err(err!("a size must be a number, not {}", show(value))),
    }
}

/// `Value.asLong()`: a number without a fraction that fits (so not -0, NaN
/// or 1e19), or a BigInt.
fn to_long(value: &Value) -> Result<i64, Error> {
    let refuse = || err!("a size must be a whole number, not {}", show(value));
    if let Some(i) = value.as_int() {
        return Ok(i as i64);
    }
    if let Some(x) = value.as_float() {
        let whole = x as i64;
        let negative_zero = x == 0.0 && x.is_sign_negative();
        // 2^63 saturates to i64::MAX, which compares equal as a double.
        if whole as f64 == x && x < 9_223_372_036_854_775_808.0 && !negative_zero {
            return Ok(whole);
        }
        return Err(refuse());
    }
    if let Some(big) = value.as_big_int() {
        return big.clone().to_i64().map_err(|_| refuse());
    }
    Err(refuse())
}

/// `Math.pow` with Java's arithmetic and JavaScript's special cases.
fn java_pow(x: f64, y: f64) -> f64 {
    if y.is_nan() || (x.abs() == 1.0 && y.is_infinite()) {
        f64::NAN
    } else {
        jmath::pow(x, y)
    }
}

/// How GraalJS converts an argument for a Java `int` parameter.
fn int_arg<'js>(ctx: &Ctx<'js>, name: &str, value: &Value<'js>) -> rquickjs::Result<i32> {
    let number = value
        .as_number()
        .filter(|x| *x == (*x as i32) as f64 && !(*x == 0.0 && x.is_sign_negative()));
    number.map(|x| x as i32).ok_or_else(|| {
        Exception::throw_type(
            ctx,
            &format!("{name}: cannot convert {} to an integer", show(value)),
        )
    })
}

/// The same for a `double` parameter: any number, nothing else.
fn double_arg<'js>(ctx: &Ctx<'js>, name: &str, value: &Value<'js>) -> rquickjs::Result<f64> {
    value.as_number().ok_or_else(|| {
        Exception::throw_type(
            ctx,
            &format!("{name}: cannot convert {} to a number", show(value)),
        )
    })
}

/// The same for a `String` parameter: a string, or null.
fn string_arg<'js>(
    ctx: &Ctx<'js>,
    name: &str,
    value: &Value<'js>,
) -> rquickjs::Result<Option<String>> {
    if value.is_null() || value.is_undefined() {
        return Ok(None);
    }
    match value.as_string() {
        Some(s) => s.to_string().map(Some),
        None => Err(Exception::throw_type(
            ctx,
            &format!("{name}: cannot convert {} to a string", show(value)),
        )),
    }
}

/// The native function behind one context object: `(method number, arguments)`.
fn host_function<'js>(ctx: &Ctx<'js>, snapshot: Rc<Snapshot>) -> rquickjs::Result<Function<'js>> {
    Function::new(
        ctx.clone(),
        move |ctx: Ctx<'js>, method: i32, args: Array<'js>| {
            dispatch(&ctx, snapshot.pos(), method, &args)
        },
    )
}

fn number<'js>(ctx: &Ctx<'js>, value: i64) -> rquickjs::Result<Value<'js>> {
    Ok(Value::new_number(ctx.clone(), value as f64))
}

/// An amount as a script sees it: hundredths of the caller's chips, whatever the hand's grain (then not always whole:
/// 12.5 for an ante of 0.125). [`units_of`] is the way back.
fn hundredths(amount: i64, grain: Grain) -> f64 {
    grain.value(amount as f64)
}

/// `[player, street, amount, type, ..]` for a list of actions.
fn flat_actions<'a>(grain: Grain, actions: impl Iterator<Item = &'a theta_preflop::betting::Action>) -> Vec<f64> {
    let mut flat = Vec::new();
    for action in actions {
        let kind = match action.kind {
            ActionKind::Fold => 0.0,
            ActionKind::Check => 1.0,
            ActionKind::Call => 2.0,
            ActionKind::Raise => 3.0,
        };
        flat.extend([action.player as f64, action.street as f64, hundredths(action.amount, grain), kind]);
    }
    flat
}

/// The methods of `ScriptDecisionContext` and `ScriptPotState`. The numbers
/// are assigned in `prelude.js`.
fn dispatch<'js>(
    ctx: &Ctx<'js>,
    pos: &Position,
    method: i32,
    args: &Array<'js>,
) -> rquickjs::Result<Value<'js>> {
    let throw = |message: &str| Exception::throw_message(ctx, message);
    let no_actor = || throw("no player is to act");
    let arg = |i: usize| args.get::<Value>(i);
    let boolean = |b: bool| Ok(Value::new_bool(ctx.clone(), b));
    let (setup, state) = (pos.setup, &pos.state);
    let grain = setup.grain;
    let amount = |units: i64| Ok(Value::new_number(ctx.clone(), hundredths(units, grain)));
    let players = setup.players() as i32;
    let small_blind = custom::small_blind_seat(setup);
    // A seat index into the chip arrays; Java throws when it is out of range.
    let seat = |name: &str| -> rquickjs::Result<usize> {
        let i = int_arg(ctx, name, &arg(0)?)?;
        if i < 0 || i >= players {
            return Err(throw(&format!(
                "Index {i} out of bounds for length {players}"
            )));
        }
        Ok(i as usize)
    };
    match method {
        0 => amount(setup.big_blind),
        1 => amount(setup.small_blind),
        2 => amount(setup.ante),
        3 | 40 => number(ctx, state.street as i64),
        4 => number(ctx, state.calls as i64),
        5 => number(ctx, state.raises as i64),
        6 => number(ctx, players as i64),
        7 => number(ctx, pos.actor.map_or(-1, |a| a as i64)),
        8 => number(ctx, small_blind as i64),
        9 => number(ctx, players as i64 - 1),
        10 => number(ctx, setup.button() as i64),
        11 => amount(pos.min_raise),
        12 => amount(pos.max_raise),
        13 => Ok(Value::new_number(ctx.clone(), custom::stack_pot_ratio(pos).ok_or_else(no_actor)?)),
        14 => boolean(custom::is_donk_bet(pos)),
        15 => boolean(custom::is_closing_action(pos)),
        20 => {
            let i = int_arg(ctx, "isPlayerInBlinds", &arg(0)?)?;
            boolean(i == small_blind || i == players - 1)
        }
        21 => amount(custom::sizing_big_blinds(pos, double_arg(ctx, "sizingBigBlinds", &arg(0)?)?)),
        22 => amount(custom::sizing_pot(pos, double_arg(ctx, "sizingPot", &arg(0)?)?).ok_or_else(no_actor)?),
        23 => amount(custom::sizing_geometric(pos, int_arg(ctx, "sizingGeometric", &arg(0)?)?).ok_or_else(no_actor)?),
        24 => {
            let hint = double_arg(ctx, "sizingGeometricHint", &arg(0)?)?;
            amount(custom::sizing_geometric_hint(pos, hint).ok_or_else(no_actor)?)
        }
        25 => {
            let Some(text) = string_arg(ctx, "sizingsPreflop", &arg(0)?)? else {
                return Err(throw("Sizing format issue for: null"));
            };
            let sizes = custom::sizings_preflop(pos, &text).map_err(|e| throw(&e.to_string()))?;
            sizes.into_iter().map(|s| hundredths(s, grain)).collect::<Vec<f64>>().into_js(ctx)
        }
        26 => {
            // HRC answers null for null.
            let Some(text) = string_arg(ctx, "sizingsPostflop", &arg(0)?)? else {
                return Ok(Value::new_null(ctx.clone()));
            };
            let sizes = custom::sizings_postflop(pos, &text).map_err(|e| throw(&e.to_string()))?;
            sizes.into_iter().map(|s| hundredths(s, grain)).collect::<Vec<f64>>().into_js(ctx)
        }
        30 => {
            let a = int_arg(ctx, "isPlayerInPosition", &arg(0)?)?;
            let b = int_arg(ctx, "isPlayerInPosition", &arg(1)?)?;
            boolean(custom::is_in_position(setup, a, b))
        }
        31 => match pos.last_raise() {
            Some(raise) => flat_actions(grain, std::iter::once(raise)).into_js(ctx),
            None => Ok(Value::new_null(ctx.clone())),
        },
        32 => flat_actions(grain, pos.actions.iter()).into_js(ctx),
        33 => {
            let street = if args.is_empty() {
                -1
            } else {
                int_arg(ctx, "getActionSequence", &arg(0)?)?
            };
            if street >= 0 && street != state.street as i32 {
                flat_actions(grain, pos.actions.iter().filter(|a| a.street as i32 == street)).into_js(ctx)
            } else {
                flat_actions(grain, pos.street_actions().iter()).into_js(ctx)
            }
        }
        41 => amount(state.pot()),
        42 => number(ctx, state.folded.count_ones() as i64),
        43 => number(ctx, state.live_players() as i64),
        44 => number(ctx, (0..state.players()).filter(|&p| state.is_all_in(p)).count() as i64),
        50 => amount(state.bets[seat("getChipsActive")?]),
        51 => amount(state.stacks[seat("getChipsRemaining")?]),
        52 => amount(state.committed[seat("getChipsDead")?]),
        53 => {
            // Java masks the shift count: seat 32 is seat 0.
            let i = int_arg(ctx, "hasPlayerFolded", &arg(0)?)?;
            boolean(state.folded & 1u32.wrapping_shl(i as u32) != 0)
        }
        54 => boolean(state.is_all_in(seat("isPlayerAllIn")?)),
        other => Err(throw(&format!("unknown method {other}"))),
    }
}

/// What the tree builder is given: the scripts for the two rule sets, and
/// the first error any call ran into. The builder cannot stop for an error,
/// so after the first one the rules offer nothing more (no sizes, no calls,
/// no further street) and the caller asks [`ScriptRules::check`] once the
/// tree is built.
pub struct ScriptRules {
    preflop: Option<Rc<Script>>,
    postflop: Option<Rc<Script>>,
    error: RefCell<Option<Error>>,
}

impl ScriptRules {
    /// One script that supplies both rule sets, as a script loaded in HRC does.
    pub fn new(source: &str) -> Result<Rc<Self>, Error> {
        let script = Rc::new(Script::load(source)?);
        Ok(Rc::new(ScriptRules {
            preflop: Some(Rc::clone(&script)),
            postflop: Some(script),
            error: RefCell::new(None),
        }))
    }

    /// One script per rule set, as HRC combines its own. Without a preflop
    /// script the tree is push or fold; without a postflop script there is
    /// no betting after the flop.
    pub fn split(preflop: Option<&str>, postflop: Option<&str>) -> Result<Rc<Self>, Error> {
        let load = |source: Option<&str>| source.map(|s| Script::load(s).map(Rc::new)).transpose();
        Ok(Rc::new(ScriptRules {
            preflop: load(preflop)?,
            postflop: load(postflop)?,
            error: RefCell::new(None),
        }))
    }

    /// The preflop rules for the tree builder.
    pub fn tree_rules(self: &Rc<Self>) -> TreeRules {
        match self.preflop {
            Some(_) => TreeRules::Custom(Custom::new(Rc::clone(self) as Rc<dyn CustomRules>)),
            None => TreeRules::PushFold,
        }
    }

    /// The postflop rules for the tree builder.
    pub fn postflop_rules(self: &Rc<Self>) -> PostflopRules {
        match self.postflop {
            Some(_) => PostflopRules::Custom(Custom::new(Rc::clone(self) as Rc<dyn CustomRules>)),
            None => PostflopRules::Off,
        }
    }

    /// The first error of a script call since the rules were made, if any.
    /// Call it after building a tree: a tree built with an error is not the
    /// script's tree.
    pub fn check(&self) -> Result<(), Error> {
        match &*self.error.borrow() {
            Some(e) => Err(e.clone().context("tree script")),
            None => Ok(()),
        }
    }

    fn ask<T: Default>(
        &self,
        script: &Option<Rc<Script>>,
        call: impl FnOnce(&Script) -> Result<T, Error>,
    ) -> T {
        let Some(script) = script else {
            return T::default();
        };
        if self.error.borrow().is_some() {
            return T::default();
        }
        call(script).unwrap_or_else(|e| {
            *self.error.borrow_mut() = Some(e);
            T::default()
        })
    }
}

impl CustomRules for ScriptRules {
    fn sizings_preflop(&self, pos: &Position) -> Vec<i64> {
        self.ask(&self.preflop, |s| s.sizings_preflop(pos))
    }

    fn can_flat_preflop(&self, pos: &Position) -> bool {
        self.ask(&self.preflop, |s| s.can_flat_preflop(pos))
    }

    fn sizings_postflop(&self, pos: &Position) -> Vec<i64> {
        self.ask(&self.postflop, |s| s.sizings_postflop(pos))
    }

    fn can_flat_postflop(&self, pos: &Position) -> bool {
        self.ask(&self.postflop, |s| s.can_flat_postflop(pos))
    }

    fn has_next_street(&self, pos: &Position) -> bool {
        self.ask(&self.postflop, |s| s.has_next_street(pos))
    }
}

/// The decisions of the tree a script builds, without solving anything; see
/// [`theta_preflop::tree::custom::decisions`]. Fails with the script's error.
pub fn decisions(
    setup: &HandSetup,
    max_active: usize,
    rules: &Rc<ScriptRules>,
    limit: usize,
) -> Result<(Vec<String>, usize), Error> {
    let tree = custom::decisions(
        setup,
        max_active,
        &rules.tree_rules(),
        &rules.postflop_rules(),
        limit,
    );
    rules.check()?;
    Ok(tree?)
}
