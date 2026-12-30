//! What a program does with `THETA_` variables at its start (theta_runtime::environment): a value it cannot read ends it with those there are, a
//! name nobody knows is told once, and neither happens to one that is in order.

use std::process::{Command, Output};

fn theta(env: &[(&str, &str)]) -> (Output, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_theta"));
    let out = c.arg("ops").envs(env.iter().copied()).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    (out, said)
}

#[test]
fn a_value_nobody_knows_ends_the_program_with_those_there_are() {
    let (out, said) = theta(&[("THETA_FGS", "clasic"), ("THETA_CACHE_MB", "2GB"), ("THETA_ICM", "classic")]);
    assert_eq!(out.status.code(), Some(2), "{said}");
    assert!(out.stdout.is_empty());
    assert!(said.contains("error: THETA_FGS=clasic: one of classic, batched\n") && said.contains("error: THETA_CACHE_MB=2GB: a whole number\n"), "{said}");
    assert!(!said.contains("THETA_ICM"), "{said}");
}

#[test]
fn a_name_nobody_knows_is_told_once() {
    let (out, said) = theta(&[("THETA_CAHCE", "off"), ("THETA_CACHE", "off")]);
    assert!(out.status.success(), "{said}");
    assert_eq!(said.matches("THETA_CAHCE").count(), 1, "{said}");
    assert!(!said.contains("THETA_CACHE "), "{said}");
}
