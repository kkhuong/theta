//! A broken script gives an error that names the function, never a panic;
//! a script cannot reach outside its context; a runaway script is stopped.

use std::time::{Duration, Instant};

use theta_preflop::betting::{HandSetup, Position};
use theta_script::{decisions, Limits, Script, ScriptRules};

const REST: &str = "
function canFlatCallPreflop(ctx) { return true; }
function getSizingsPostflop(ctx) { return [ctx.sizingPot(1)]; }
function hasNextStreetBetting(ctx) { return ctx.getStreet() < 1; }
";

fn setup() -> HandSetup {
    HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0)
        .with_compat(theta_preflop::compat::mode())
}

/// The error of building a heads-up tree from `source`.
fn error(source: &str) -> String {
    match ScriptRules::new(source) {
        Err(message) => message.to_string(),
        Ok(rules) => decisions(&setup(), 2, &rules, 10_000).expect_err("the script should fail").to_string(),
    }
}

/// With `getSizingsPreflop` returning the expression.
fn preflop(expression: &str) -> String {
    error(&format!(
        "function getSizingsPreflop(ctx) {{ return {expression}; }}{REST}"
    ))
}

#[test]
fn errors_name_the_function() {
    // Syntax errors and exceptions while loading.
    let e = error("function getSizingsPreflop(ctx) { return [25000; }");
    assert!(
        e.starts_with("the script: SyntaxError") && e.contains("script.js:1"),
        "{e}"
    );
    assert_eq!(
        error("throw new Error('at load');"),
        "the script: Error: at load (at <eval> (script.js:1:11))"
    );
    // Missing and misdefined functions.
    assert_eq!(
        error("var x = 1;"),
        "tree script: getSizingsPreflop: the script does not define this function"
    );
    assert_eq!(
        error("function getSizingsPreflop(ctx) { return [25000]; }"),
        "tree script: canFlatCallPreflop: the script does not define this function"
    );
    let e = error(&format!("var getSizingsPreflop = 5;{REST}"));
    assert_eq!(
        e,
        "tree script: getSizingsPreflop: the script defines this name as a int, not a function"
    );
    let e = error("function getSizingsPreflop(c) { return [25000]; } function canFlatCallPreflop(c) { return true; }");
    assert!(
        e.starts_with("tree script: hasNextStreetBetting: the script does not define"),
        "{e}"
    );
    // Exceptions, of the script and of the context.
    assert!(preflop("(function(){ throw new Error('boom'); })()")
        .starts_with("tree script: getSizingsPreflop: Error: boom"));
    assert_eq!(
        preflop("(function(){ throw 'plain'; })()"),
        "tree script: getSizingsPreflop: plain"
    );
    assert!(preflop("ctx.noSuchMethod()").contains("getSizingsPreflop: TypeError: not a function"));
    assert!(preflop("undefinedName + 1").contains("getSizingsPreflop: ReferenceError"));
    assert!(preflop("[ctx.getPotState().getChipsActive(7)]")
        .contains("Index 7 out of bounds for length 2"));
    assert!(preflop("ctx.sizingsPreflop('2 big blinds')")
        .contains("Sizing format issue for: 2 big blinds"));
    assert!(preflop("ctx.sizingPot()").contains("sizingPot: Arity error - expected: 1 actual: 0"));
    assert!(preflop("ctx.sizingPot('1')")
        .contains("sizingPot: cannot convert the string \"1\" to a number"));
    assert!(preflop("ctx.sizingGeometric(2.5)")
        .contains("sizingGeometric: cannot convert 2.5 to an integer"));
    assert!(preflop("(function f(){ return f(); })()").contains("getSizingsPreflop: "));
    // Wrong return types.
    assert_eq!(
        preflop("250.5"),
        "tree script: getSizingsPreflop: a size must be a whole number, not 250.5"
    );
    assert_eq!(
        preflop("['300']"),
        "tree script: getSizingsPreflop: a size must be a whole number, not the string \"300\""
    );
    assert_eq!(
        preflop("undefined"),
        "tree script: getSizingsPreflop: a size must be a whole number, not undefined"
    );
    assert_eq!(
        preflop("[[1]]"),
        "tree script: getSizingsPreflop: a size must be a whole number, not a list"
    );
    assert!(preflop("[NaN]").contains("not NaN") && preflop("[1e19]").contains("whole number"));
    let e = error(&format!(
        "function getSizingsPreflop(ctx) {{ return [25000]; }}{}",
        REST.replace("return true", "return 1")
    ));
    assert_eq!(
        e,
        "tree script: canFlatCallPreflop: must return true or false, not 1"
    );
    let e = error(&format!(
        "function getSizingsPreflop(ctx) {{ return [25000]; }}{}",
        REST.replace("ctx.getStreet() < 1", "'yes'")
    ));
    assert_eq!(
        e,
        "tree script: hasNextStreetBetting: must return true or false, not the string \"yes\""
    );
    let e = error(&format!(
        "function getSizingsPreflop(ctx) {{ return [25000]; }}{REST}var canFlatCallPostflop = 7;"
    ));
    assert!(
        e.starts_with("tree script: canFlatCallPostflop: the script defines this name as"),
        "{e}"
    );
    // Asking for the acting player's sizes when nobody is to act.
    let e = error(&format!(
        "function getSizingsPreflop(ctx) {{ return [25000]; }}{}",
        REST.replace("ctx.getStreet() < 1", "ctx.sizingPot(1) > 0")
    ));
    assert_eq!(e, "tree script: hasNextStreetBetting: Error: no player is to act (at hasNextStreetBetting (script.js:4:49))");
}

/// After an error the rules offer nothing, so the tree builder finishes at
/// once, and the error stays the first one.
#[test]
fn the_first_error_is_kept() {
    let source = format!("var calls = 0; function getSizingsPreflop(ctx) {{ if (++calls > 2) throw new Error('call ' + calls); return [25000]; }}{REST}");
    let rules = ScriptRules::new(&source).unwrap();
    assert!(rules.check().is_ok());
    let setup = setup();
    let tree = theta_preflop::tree::custom::decisions(
        &setup,
        2,
        &rules.tree_rules(),
        &rules.postflop_rules(),
        10_000,
    );
    assert!(tree.is_ok(), "the builder itself does not fail");
    assert!(rules
        .check()
        .unwrap_err().to_string()
        .starts_with("tree script: getSizingsPreflop: Error: call 3"));
}

#[test]
fn the_script_is_confined() {
    let script = Script::load("").unwrap();
    let setup = setup();
    let pos = Position::new(&setup);
    let eval = |expression: &str| {
        script.eval_with_context(&pos, &format!("function(ctx) {{ return {expression}; }}"))
    };
    // Nothing to reach files, the network, the process or other code with.
    let names = "require, process, std, os, fetch, XMLHttpRequest, WebSocket, setTimeout, setInterval, load, read, readFile, \
                 readline, scriptArgs, quit, exit, Java, Polyglot, Graal, Deno, Bun, global, window, importScripts, Worker, bjson";
    for name in names.split(',').map(str::trim) {
        assert_eq!(
            eval(&format!("typeof {name}")).unwrap(),
            "undefined",
            "{name}"
        );
    }
    // No module loader: static imports do not parse in a script, dynamic ones fail.
    assert!(Script::load("import * as std from 'std';").is_err());
    assert!(Script::load("import * as os from 'os'; os.exec(['ls']);").is_err());
    let loaded = eval("(function(){ var seen = 'pending'; import('std').then(m => { seen = 'loaded'; }, e => { seen = 'failed'; }); return seen; })()");
    assert_ne!(loaded.unwrap_or_else(|e| e.to_string()), "loaded");
    // The helpers the Rust side uses are not reachable, the context is read-only.
    assert_eq!(eval("typeof host").unwrap(), "undefined");
    assert_eq!(eval("Object.getOwnPropertyNames(globalThis).filter(n => /host|native|helper/i.test(n)).length").unwrap(), "0");
    assert_eq!(eval("(function(){ ctx.getBetCount = function(){ return 99; }; ctx.extra = 1; return [ctx.getBetCount(), ctx.extra]; })()").unwrap(), "1,");
    assert_eq!(eval("Object.isFrozen(ctx) && Object.isFrozen(Object.getPrototypeOf(ctx)) && Object.isFrozen(RAISE)").unwrap(), "true");
    // What is there: the language, the constants, and output to standard error.
    assert_eq!(eval("[typeof console.log, typeof print, typeof JSON, typeof Math, typeof Map, PREFLOP, RIVER]").unwrap(), "function,function,object,object,function,0,3");
}

#[test]
fn runaway_scripts_are_stopped() {
    let limits = Limits {
        call_time: Duration::from_millis(300),
        memory: 32 << 20,
    };
    let setup = setup();
    let pos = Position::new(&setup);
    // An endless loop, in a function and while loading.
    let script = Script::load_with(
        "function getSizingsPreflop(ctx) { while (true) {} }",
        limits,
    )
    .unwrap();
    let started = Instant::now();
    assert_eq!(
        script.sizings_preflop(&pos).unwrap_err().to_string(),
        "getSizingsPreflop: stopped after 0.3 seconds"
    );
    // windows: a script without the limit never ends; the bar is 16 times the limit
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(Script::load_with("for (;;) {}", limits)
        .err()
        .unwrap()
        .to_string().starts_with("the script: stopped after"));
    // The script cannot swallow the stop, and the context works afterwards.
    let script = Script::load_with(
        "var n = 0; function getSizingsPreflop(ctx) { if (n++ == 0) { for (;;) { try { for (;;) {} } catch (e) {} } } return [30000]; }",
        limits,
    )
    .unwrap();
    assert!(script
        .sizings_preflop(&pos)
        .unwrap_err().to_string()
        .contains("stopped after"));
    assert_eq!(script.sizings_preflop(&pos).unwrap(), [30_000]);
    // Unbounded memory and unbounded recursion.
    let script = Script::load_with("function getSizingsPreflop(ctx) { var a = []; for (;;) a.push(new Array(100000).fill(7)); }", limits).unwrap();
    assert!(script.sizings_preflop(&pos).is_err());
    assert!(script.memory_used() < 64 << 20);
    let script = Script::load_with(
        "function f(n) { return f(n + 1) + 1; } function getSizingsPreflop(ctx) { return f(0); }",
        limits,
    )
    .unwrap();
    assert!(script
        .sizings_preflop(&pos)
        .unwrap_err().to_string()
        .starts_with("getSizingsPreflop: "));
}

/// What a script sees and returns, on a known position.
#[test]
fn a_small_script() {
    let source = "
        var OPEN = 2.5;
        function getSizingsPreflop(ctx) { return ctx.getBetCount() == 1 ? [ctx.sizingBigBlinds(OPEN), ctx.sizingAllIn()] : ctx.sizingAllIn(); }
        function canFlatCallPreflop(ctx) { return ctx.getBetCount() > 1; }
        function getSizingsPostflop(ctx) { return []; }
        function hasNextStreetBetting(ctx) { return false; }
    ";
    let setup = setup();
    let pos = Position::new(&setup);
    let script = Script::load(source).unwrap();
    assert_eq!(script.sizings_preflop(&pos).unwrap(), [25_000, 100_000]);
    assert!(!script.can_flat_preflop(&pos).unwrap());
    assert!(
        script.can_flat_postflop(&pos).unwrap(),
        "true when the script does not define it"
    );
    let raised = pos.raise_to(25_000);
    assert_eq!(script.sizings_preflop(&raised).unwrap(), [100_000]);
    assert!(script.can_flat_preflop(&raised).unwrap());
    // Settings are appended as HRC does.
    let script = Script::load(&theta_script::with_settings(
        source,
        [("OPEN", "3".to_string())],
    ))
    .unwrap();
    assert_eq!(script.sizings_preflop(&pos).unwrap(), [30_000, 100_000]);
    let rules = ScriptRules::new(source).unwrap();
    let (tree, ends) = decisions(&setup, 2, &rules, 100).unwrap();
    assert_eq!(
        tree,
        [
            "[]|0|[F];[R250];[R1000]",
            "[F]|1|[X]",
            "[R250]|1|[F];[C150];[R1000]",
            "[R250, R1000]|0|[F];[C750]",
            "[R1000]|1|[F];[C900]"
        ]
    );
    assert_eq!(ends, 7);
}
