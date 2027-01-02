//! The solving methods nothing offers (docs/reference/research-methods.md): taken by name as before, kept by a file and what is done with it, and named by
//! no schema and no error.

use serde_json::{json, Value};
use theta_postflop::method::{CfrVariant, RESEARCH_METHODS};

const HIDDEN: [&str; 9] = ["linear", "dcfr-pf", "pcfr+", "pdcfr+", "sapcfr+", "apcfr+", "apdcfr+", "sapdcfr+", "iro-prm+"];

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn schema(op: &str, property: &str) -> Value {
    theta_api::operations().into_iter().find(|o| o.name == op).unwrap().input_schema["properties"][property].clone()
}

#[test]
fn a_hidden_method_solves_and_its_file_goes_on_with_it() {
    let dir = theta_runtime::tempdir::TempDir::new("research");
    for name in HIDDEN {
        let file = dir.path().join(format!("{name}.theta")).display().to_string();
        let r = call(
            "postflop_solve",
            json!({"board": "Ks7s2c4c9h", "pot": 100, "ante": 0, "stack": 250, "oop_range": "TT+,AQs+,87s", "ip_range": "99+,AJs+,KQs", "bunching": "none", "device": "cpu", "threads": 1,
                "bets": {"river": {"bet": "50", "raise": "60"}}, "cfr_variant": name, "accuracy": 0, "max_iterations": 200, "handle": name, "save": file}),
        );
        assert_eq!(r["run"]["cfr_variant"], name);
        assert!(!r["warnings"].to_string().contains(name), "{}", r["warnings"]);
        let opened = call("postflop_load", json!({"file": file, "handle": format!("{name}-file")}));
        assert_eq!((&opened["cfr_variant"], &opened["spot"]["cfr_variant"]), (&json!(name), &json!(name)));
        assert_eq!(opened["game_value"], r["game_value"], "{name}");
        // On from the file as on from the spot.
        let on = |h: &str| call("postflop_resolve", json!({"handle": h, "accuracy": 0, "max_iterations": 50}));
        let (a, b) = (on(name), on(&format!("{name}-file")));
        assert_eq!((&b["run"]["cfr_variant"], &a["results"]["game_value"]), (&json!(name), &b["results"]["game_value"]));
        for h in [name.to_string(), format!("{name}-file")] {
            call("postflop_close", json!({"handle": h}));
        }
    }
}

#[test]
fn schemas_and_errors_name_the_shown_ones_and_the_page() {
    let two = schema("postflop_solve", "cfr_variant");
    let listed = |s: &Value| s["anyOf"][0]["enum"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(listed(&two), ["auto", "dcfr", "dcfr-g3", "dcfr-g4", "dcfr+"]);
    let errors = [CfrVariant::parse("nope").unwrap_err(), theta_postflop::support::named(theta_postflop::support::Solver::Cpu, CfrVariant::Mccfr).unwrap_err()];
    // (A linear range is something else.)
    let every = theta_api::operations().iter().map(|o| o.input_schema.to_string()).collect::<String>().replace("linear", "");
    for (text, says) in [(two.to_string(), true), (errors[0].clone().into(), true), (errors[1].clone().into(), true), (every, false)] {
        assert!(!says || text.contains(RESEARCH_METHODS), "{text}");
        let words: Vec<&str> = text.split(|c: char| !(c.is_alphanumeric() || "+-".contains(c))).collect();
        assert!(HIDDEN.iter().all(|h| !words.contains(h)), "{}", HIDDEN.iter().filter(|h| words.contains(h)).map(|h| h.to_string()).collect::<Vec<_>>().join(", "));
    }
    // Every name is either offered or on the page, and everything a hidden one was taken for still takes it.
    let page = include_str!("../../../docs/reference/research-methods.md");
    for v in CfrVariant::ALL.into_iter().filter(|v| !CfrVariant::SHOWN.contains(v)) {
        assert!(page.contains(&format!("`{}`", v.name())) && CfrVariant::parse(v.name()) == Ok(v));
    }
    for n in theta_postflop::support::variants(theta_postflop::support::Solver::ManyCpu).filter(|a| !CfrVariant::SHOWN.contains(a)).map(CfrVariant::name) {
        assert!(HIDDEN.contains(&n) && page.contains(&format!("| `{n}`")), "{n}");
    }
    assert!(HIDDEN.iter().all(|h| CfrVariant::ALL.iter().any(|v| v.name() == *h)));
}
