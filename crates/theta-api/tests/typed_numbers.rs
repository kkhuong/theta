//! A number written as a text with a comma (`"1,5"`) is refused by every argument of every operation that takes one number, never taken as 1, 15 or the
//! default, and the error says how to write it. The arguments come from the schemas: a new one is in it by itself.

use serde_json::{json, Value};

/// What the error ends with where the argument takes one number; None: it takes something else.
fn asks_for(schema: &Value) -> Option<&'static str> {
    let kinds = match &schema["type"] {
        Value::String(one) => vec![one.as_str()],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => return None,
    };
    match () {
        () if kinds.contains(&"string") => None,
        () if kinds.contains(&"number") => Some("\"1,5\": write 1.5, without quotes"),
        // (A count has no decimals: nobody is told to write 1.5.)
        () if kinds.contains(&"integer") => Some("\"1,5\""),
        () => None,
    }
}

/// What an operation asks for before it reads its numbers, where it does.
fn needed(operation: &str) -> Value {
    match operation {
        "play_new" => json!({"stack_bb": 20, "ante": "none"}),
        "postflop_solve" => json!({"board": "Kh7d2c5s9h", "pot": 10, "stack": 10, "oop_range": "AA", "ip_range": "QQ", "ante": 0}),
        "postflop_solve_multiway" => {
            let players = ["AA", "QQ", "JJ"].map(|range| json!({"range": range, "stack": 10}));
            json!({"board": "Kh7d2c5s9h", "pot": 10, "players": players})
        }
        _ => json!({}),
    }
}

#[test]
fn a_comma_for_decimals_is_refused_with_how_to_write_it() {
    let (mut asked, mut taken, mut unsaid) = (0, vec![], vec![]);
    for op in theta_api::operations() {
        for (name, schema) in op.input_schema["properties"].as_object().into_iter().flatten() {
            let Some(end) = asks_for(schema) else { continue };
            asked += 1;
            let mut args = needed(op.name);
            args[name] = json!("1,5");
            match theta_api::call(op.name, &args) {
                Ok(_) => taken.push(format!("{} {name}", op.name)),
                Err(e) if e.to_string().ends_with(end) => {}
                // (One of three numbers: it names them.)
                Err(e) if name == "parts_of_a_chip" && e.contains("must be 100, 10000 or 1000000") => {}
                Err(e) => unsaid.push(format!("{} {name}: {e}", op.name)),
            }
        }
    }
    assert!(asked > 150, "{asked}");
    assert!(taken.is_empty(), "{taken:#?}");
    assert!(unsaid.is_empty(), "{} of {asked}: {unsaid:#?}", unsaid.len());
}

/// The sentence for a person says the same as the error: that the pot has to be above 0 is no answer to "1,5".
#[test]
fn a_person_is_told_how_to_write_it_too() {
    let error = theta_api::call("postflop_solve", &json!({"board": "Kh7d2c5s9h", "pot": "1,5", "stack": 10, "oop_range": "AA", "ip_range": "QQ", "ante": 0})).map(|_| ()).unwrap_err();
    assert_eq!(theta_runtime::fault::of(&error).unwrap().plain, "Pot must be a number: write 1.5, without quotes.");
}
