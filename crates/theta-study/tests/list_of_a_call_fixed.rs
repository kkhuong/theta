//! A call that leaves the method of bunching to the solve has no list before it is solved: the solve may settle on another method than the list would say.
//! In a program with the fixed behaviour, as the built ones are: HRC's (cargo's tests) counts nobody who folded unless a call names the method.

use serde_json::{json, Value};
use theta_study::spots::resolved::Inputs;

#[test]
fn a_method_left_to_the_solve_is_not_written_down() {
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    let list = |bunching: Value| {
        Inputs::of_call(&json!({"board": "Kh9h5d2d3c", "pot": 100, "stack": 200, "ante": 0, "oop_range": "QQ", "ip_range": "JJ", "bunching": bunching}))
    };
    let folded = json!([{"seat": "HJ", "range": "22+"}]);
    assert!(list(json!({"folded": folded})).unwrap_err().contains("name the method"));
    assert!(list(json!({"folded": folded, "method": "none"})).unwrap().nobody_folded());
    assert!(!list(json!({"folded": folded, "method": "marginal", "counting": {"groups": 1}})).unwrap().nobody_folded());
}
